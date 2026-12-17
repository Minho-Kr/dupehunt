use base64::Engine;
use image::imageops::FilterType;
use rayon::prelude::*;
use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::cache::HashCache;
use crate::imghash::{hamming, hash, Algo};
use crate::scan::FileEntry;
use crate::util::{html_escape, human_bytes, Progress};

pub const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "bmp", "webp", "tif", "tiff"];

#[derive(Debug, Clone, Serialize)]
pub struct ImageInfo {
    pub path: PathBuf,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub hash: String,
    /// Hamming distance to the group's reference image (the largest one).
    pub distance: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimilarGroup {
    pub images: Vec<ImageInfo>,
    pub max_distance: u32,
}

type HashResult = (FileEntry, Result<(u64, (u32, u32)), String>, bool);

struct Hashed {
    file: FileEntry,
    hash: u64,
    dims: (u32, u32),
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Group indices whose hashes are within `threshold` bits (single linkage).
pub fn cluster(hashes: &[u64], threshold: u32) -> Vec<Vec<usize>> {
    let n = hashes.len();
    let edges: Vec<(usize, usize)> = (0..n)
        .into_par_iter()
        .flat_map_iter(|i| ((i + 1)..n).filter(move |&j| hamming(hashes[i], hashes[j]) <= threshold).map(move |j| (i, j)))
        .collect();
    let mut parent: Vec<usize> = (0..n).collect();
    for (a, b) in edges {
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        if ra != rb {
            parent[ra.max(rb)] = ra.min(rb);
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..n {
        let r = find(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    groups.into_values().filter(|g| g.len() > 1).collect()
}

pub fn find_similar(
    files: Vec<FileEntry>,
    algo: Algo,
    threshold: u32,
    cache: &mut HashCache,
    progress: bool,
    warnings: &mut Vec<String>,
) -> Vec<SimilarGroup> {
    let p = Progress::new("image hash", files.len(), progress);
    let results: Vec<HashResult> = files
        .into_par_iter()
        .map(|f| {
            let cached = cache.get(&f).and_then(|c| {
                let h = match algo {
                    Algo::Dhash => c.dhash,
                    Algo::Phash => c.phash,
                };
                Some((h?, c.dims?))
            });
            let r = match cached {
                Some(v) => (Ok(v), true),
                None => {
                    let r = image::ImageReader::open(&f.path)
                        .and_then(|r| r.with_guessed_format())
                        .map_err(|e| e.to_string())
                        .and_then(|r| r.decode().map_err(|e| e.to_string()))
                        .map(|img| (hash(&img, algo), (img.width(), img.height())));
                    (r, false)
                }
            };
            p.inc();
            (f, r.0, r.1)
        })
        .collect();
    p.finish();

    let mut hashed = Vec::new();
    for (file, r, hit) in results {
        match r {
            Ok((h, dims)) => {
                if !hit {
                    cache.update(&file, |e| {
                        match algo {
                            Algo::Dhash => e.dhash = Some(h),
                            Algo::Phash => e.phash = Some(h),
                        }
                        e.dims = Some(dims);
                    });
                }
                hashed.push(Hashed { file, hash: h, dims });
            }
            Err(e) => warnings.push(format!("{}: cannot decode image: {e}", file.path.display())),
        }
    }
    hashed.sort_by(|a, b| a.file.path.cmp(&b.file.path));
    let hashes: Vec<u64> = hashed.iter().map(|h| h.hash).collect();
    let mut groups: Vec<SimilarGroup> = cluster(&hashes, threshold)
        .into_iter()
        .map(|idx| {
            let mut members: Vec<&Hashed> = idx.iter().map(|&i| &hashed[i]).collect();
            // Reference = highest resolution, then largest file.
            members.sort_by(|a, b| {
                (b.dims.0 as u64 * b.dims.1 as u64, b.file.size)
                    .cmp(&(a.dims.0 as u64 * a.dims.1 as u64, a.file.size))
                    .then_with(|| a.file.path.cmp(&b.file.path))
            });
            let reference = members[0].hash;
            let images: Vec<ImageInfo> = members
                .iter()
                .map(|m| ImageInfo {
                    path: m.file.path.clone(),
                    size: m.file.size,
                    width: m.dims.0,
                    height: m.dims.1,
                    hash: format!("{:016x}", m.hash),
                    distance: hamming(reference, m.hash),
                })
                .collect();
            let max_distance = images.iter().map(|i| i.distance).max().unwrap_or(0);
            SimilarGroup { images, max_distance }
        })
        .collect();
    groups.sort_by(|a, b| b.images.len().cmp(&a.images.len()).then_with(|| a.images[0].path.cmp(&b.images[0].path)));
    groups
}

fn thumbnail_data_uri(path: &Path, max: u32) -> Option<String> {
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let t = img.resize(max, max, FilterType::Triangle).to_rgb8();
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 80).encode_image(&t).ok()?;
    Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(buf)))
}

/// Self-contained HTML review page with embedded thumbnails.
pub fn html_report(groups: &[SimilarGroup], algo: Algo, threshold: u32) -> String {
    let thumbs: Vec<Vec<Option<String>>> = groups
        .par_iter()
        .map(|g| g.images.iter().map(|i| thumbnail_data_uri(&i.path, 240)).collect())
        .collect();
    let mut s = String::new();
    s.push_str(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>dupehunt — similar images</title><style>\
body{font-family:system-ui,-apple-system,Segoe UI,sans-serif;margin:24px;background:#f6f7f9;color:#1d2330}\
h1{font-size:22px;margin:0 0 4px}.meta{color:#5b6475;margin-bottom:20px}\
.group{background:#fff;border:1px solid #dde1e8;border-radius:10px;padding:14px;margin-bottom:18px}\
.group h2{font-size:15px;margin:0 0 10px}.row{display:flex;gap:14px;flex-wrap:wrap}\
.card{width:250px;border:1px solid #e4e7ee;border-radius:8px;padding:6px;background:#fafbfc}\
.card.ref{border-color:#2f7d4f;box-shadow:0 0 0 2px #2f7d4f33}\
.card img{width:240px;height:240px;object-fit:contain;background:#eceff4;border-radius:4px;display:block}\
.p{font-size:12px;word-break:break-all;margin:6px 0 2px}.d{font-size:12px;color:#5b6475}\
.badge{display:inline-block;font-size:11px;padding:1px 6px;border-radius:9px;background:#2f7d4f;color:#fff;margin-left:4px}\
</style></head><body>",
    );
    let total: usize = groups.iter().map(|g| g.images.len()).sum();
    s.push_str(&format!(
        "<h1>Similar images</h1><div class=\"meta\">{} groups · {} images · algorithm {:?} · threshold {} bits. Reference (largest) image is outlined in green.</div>",
        groups.len(),
        total,
        algo,
        threshold
    ));
    for (gi, (g, th)) in groups.iter().zip(thumbs).enumerate() {
        s.push_str(&format!(
            "<div class=\"group\"><h2>Group {} — {} images, max distance {}</h2><div class=\"row\">",
            gi + 1,
            g.images.len(),
            g.max_distance
        ));
        for (ii, (img, t)) in g.images.iter().zip(th).enumerate() {
            let cls = if ii == 0 { "card ref" } else { "card" };
            let imgtag = match t {
                Some(uri) => format!("<img src=\"{uri}\" alt=\"\">"),
                None => "<div style=\"height:240px\">(no preview)</div>".into(),
            };
            let badge = if ii == 0 { "<span class=\"badge\">reference</span>" } else { "" };
            s.push_str(&format!(
                "<div class=\"{cls}\">{imgtag}<div class=\"p\">{}</div><div class=\"d\">{}×{} · {} · distance {}{badge}</div></div>",
                html_escape(&img.path.to_string_lossy()),
                img.width,
                img.height,
                human_bytes(img.size),
                img.distance
            ));
        }
        s.push_str("</div></div>");
    }
    if groups.is_empty() {
        s.push_str("<p>No similar images found.</p>");
    }
    s.push_str("</body></html>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imghash::test_image;
    use crate::scan::{scan, ScanOptions};

    #[test]
    fn cluster_is_transitive() {
        // 0~1 (1 bit), 1~2 (1 bit), 3 far away.
        let hs = [0b000u64, 0b001, 0b011, u64::MAX];
        assert_eq!(cluster(&hs, 1), vec![vec![0, 1, 2]]);
        assert!(cluster(&hs, 0).is_empty());
    }

    #[test]
    fn finds_resized_copy_and_writes_html() {
        let d = tempfile::tempdir().unwrap();
        let a = test_image(5, 400, 300);
        a.save(d.path().join("orig.png")).unwrap();
        a.resize(160, 120, FilterType::Lanczos3).save(d.path().join("small.jpg")).unwrap();
        test_image(17, 400, 300).save(d.path().join("other.png")).unwrap();
        std::fs::write(d.path().join("broken.jpg"), b"not an image").unwrap();
        let opts = ScanOptions { extensions: IMAGE_EXTS.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        let (files, _) = scan(&[d.path().to_path_buf()], &opts).unwrap();
        let mut w = vec![];
        let groups = find_similar(files, Algo::Phash, 8, &mut HashCache::disabled(), false, &mut w);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].images.len(), 2);
        assert!(groups[0].images[0].path.ends_with("orig.png"), "largest is reference");
        assert_eq!(w.len(), 1, "broken image is reported as a warning");
        let html = html_report(&groups, Algo::Phash, 8);
        assert!(html.contains("data:image/jpeg;base64,"));
        assert_eq!(html.matches("<img ").count(), 2);
    }
}
