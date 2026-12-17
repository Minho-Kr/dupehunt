use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;

use crate::cache::HashCache;
use crate::hashing::{full_hash, is_partial_full, partial_hash};
use crate::scan::FileEntry;
use crate::util::Progress;

/// A set of files with identical content.
#[derive(Debug, Clone)]
pub struct DupGroup {
    pub size: u64,
    pub hash: String,
    pub files: Vec<FileEntry>,
}

impl DupGroup {
    /// Bytes that could be reclaimed by keeping just one copy.
    pub fn wasted(&self) -> u64 {
        self.size * (self.files.len() as u64 - 1)
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Stats {
    pub files_scanned: usize,
    pub size_candidates: usize,
    pub partial_candidates: usize,
    pub cache_hits: usize,
    pub read_errors: usize,
}

fn group_by<K: std::hash::Hash + Eq>(items: Vec<(K, FileEntry)>) -> Vec<Vec<FileEntry>> {
    let mut map: HashMap<K, Vec<FileEntry>> = HashMap::new();
    for (k, f) in items {
        map.entry(k).or_default().push(f);
    }
    map.into_values().filter(|v| v.len() > 1).collect()
}

/// size -> partial hash -> full hash pipeline. Each stage only looks at
/// files that still have a potential twin.
pub fn find_duplicates(
    files: Vec<FileEntry>,
    cache: &mut HashCache,
    progress: bool,
    warnings: &mut Vec<String>,
) -> (Vec<DupGroup>, Stats) {
    let mut stats = Stats { files_scanned: files.len(), ..Default::default() };

    // Stage 1: size.
    let by_size: Vec<FileEntry> =
        group_by(files.into_iter().map(|f| (f.size, f)).collect()).into_iter().flatten().collect();
    stats.size_candidates = by_size.len();

    // Stage 2: partial hash (first + last 64 KiB).
    let p = Progress::new("partial hash", by_size.len(), progress);
    let partial: Vec<(FileEntry, std::io::Result<String>, bool)> = by_size
        .into_par_iter()
        .map(|f| {
            let res = match cache.get(&f).and_then(|c| c.partial.clone()) {
                Some(h) => (Ok(h), true),
                None => (partial_hash(&f.path, f.size), false),
            };
            p.inc();
            (f, res.0, res.1)
        })
        .collect();
    p.finish();
    let mut keyed = Vec::new();
    for (f, r, hit) in partial {
        match r {
            Ok(h) => {
                if hit {
                    stats.cache_hits += 1;
                } else {
                    let hc = h.clone();
                    let small = is_partial_full(f.size);
                    cache.update(&f, |e| {
                        e.partial = Some(hc.clone());
                        if small {
                            e.full = Some(hc);
                        }
                    });
                }
                keyed.push(((f.size, h), f));
            }
            Err(e) => {
                stats.read_errors += 1;
                warnings.push(format!("{}: {e}", f.path.display()));
            }
        }
    }
    let by_partial: Vec<FileEntry> = group_by(keyed).into_iter().flatten().collect();
    stats.partial_candidates = by_partial.len();

    // Stage 3: full hash (skipped for small files whose partial hash is already full).
    let p = Progress::new("full hash", by_partial.len(), progress);
    let full: Vec<(FileEntry, std::io::Result<String>, bool)> = by_partial
        .into_par_iter()
        .map(|f| {
            let cached = cache.get(&f).and_then(|c| c.full.clone());
            let res = match cached {
                Some(h) => (Ok(h), true),
                None => (full_hash(&f.path), false),
            };
            p.inc();
            (f, res.0, res.1)
        })
        .collect();
    p.finish();
    let mut keyed = Vec::new();
    for (f, r, hit) in full {
        match r {
            Ok(h) => {
                if !hit {
                    let hc = h.clone();
                    cache.update(&f, |e| e.full = Some(hc));
                }
                keyed.push(((f.size, h), f));
            }
            Err(e) => {
                stats.read_errors += 1;
                warnings.push(format!("{}: {e}", f.path.display()));
            }
        }
    }
    let mut map: HashMap<(u64, String), Vec<FileEntry>> = HashMap::new();
    for (k, f) in keyed {
        map.entry(k).or_default().push(f);
    }
    let mut groups: Vec<DupGroup> = map
        .into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|((size, hash), mut files)| {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            DupGroup { size, hash, files }
        })
        .collect();
    groups.sort_by(|a, b| b.wasted().cmp(&a.wasted()).then_with(|| a.files[0].path.cmp(&b.files[0].path)));
    (groups, stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn finds_exact_duplicates_only() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        fs::create_dir(r.join("x")).unwrap();
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let mut big2 = big.clone();
        big2[150_000] ^= 1; // same size, same ends, different middle
        fs::write(r.join("big1.bin"), &big).unwrap();
        fs::write(r.join("x/big1-copy.bin"), &big).unwrap();
        fs::write(r.join("big2.bin"), &big2).unwrap();
        fs::write(r.join("s1.txt"), b"same small").unwrap();
        fs::write(r.join("x/s2.txt"), b"same small").unwrap();
        fs::write(r.join("s3.txt"), b"diff small").unwrap();
        let (files, _) = scan(&[r.to_path_buf()], &ScanOptions { min_size: 1, ..Default::default() }).unwrap();
        let mut w = vec![];
        let (groups, stats) = find_duplicates(files, &mut HashCache::disabled(), false, &mut w);
        assert_eq!(stats.files_scanned, 6);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[0].size, 300_000);
        assert!(groups[0].files.iter().all(|f| f.path.to_string_lossy().contains("big1")));
        assert_eq!(groups[1].wasted(), 10);
    }

    #[test]
    fn cache_is_reused_on_rescan() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("data");
        fs::create_dir(&r).unwrap();
        for i in 0..3 {
            fs::write(r.join(format!("f{i}")), vec![42u8; 200_000]).unwrap();
        }
        let cache_path = d.path().join("cache.json");
        let opts = ScanOptions { min_size: 1, ..Default::default() };
        let mut cache = HashCache::load(&cache_path).unwrap();
        let (files, _) = scan(std::slice::from_ref(&r), &opts).unwrap();
        let (g1, s1) = find_duplicates(files, &mut cache, false, &mut vec![]);
        cache.save().unwrap();
        assert_eq!(s1.cache_hits, 0);
        let mut cache2 = HashCache::load(&cache_path).unwrap();
        assert_eq!(cache2.len(), 3);
        let (files, _) = scan(std::slice::from_ref(&r), &opts).unwrap();
        let (g2, s2) = find_duplicates(files, &mut cache2, false, &mut vec![]);
        assert_eq!(s2.cache_hits, 3);
        assert_eq!(g1[0].hash, g2[0].hash);
    }
}
