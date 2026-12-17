use anyhow::{Context, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use crate::util::mtime_ns;

/// Marker file written into quarantine folders so later scans skip them.
pub const QUARANTINE_MARKER: &str = ".dupehunt-quarantine";

/// One regular file found during a scan.
#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    /// Index into the list of scan roots this file was found under.
    pub root: usize,
    pub size: u64,
    pub mtime_ns: i64,
    /// (device, inode) on Unix; used to recognise files that are already hard links.
    pub file_id: Option<(u64, u64)>,
}

#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub min_size: u64,
    pub max_size: Option<u64>,
    pub hidden: bool,
    /// Only keep files whose lowercase extension is in this list (empty = all).
    pub extensions: Vec<String>,
}

fn build_set(patterns: &[String]) -> Result<Option<GlobSet>> {
    if patterns.is_empty() {
        return Ok(None);
    }
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        b.add(Glob::new(p).with_context(|| format!("invalid glob: {p}"))?);
    }
    Ok(Some(b.build()?))
}

fn matches(set: &GlobSet, rel: &Path) -> bool {
    let rel_s = rel.to_string_lossy().replace('\\', "/");
    if set.is_match(&rel_s) {
        return true;
    }
    rel.file_name().map(|n| set.is_match(Path::new(n))).unwrap_or(false)
}

#[cfg(unix)]
fn file_id(meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn file_id(_meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    None
}

/// Walk the roots and return every regular file that passes the filters.
/// Symbolic links are never followed nor reported. Returns entries and a
/// list of warnings (unreadable directories etc).
pub fn scan(roots: &[PathBuf], opts: &ScanOptions) -> Result<(Vec<FileEntry>, Vec<String>)> {
    let include = build_set(&opts.include)?;
    let exclude = build_set(&opts.exclude)?;
    let exts: Vec<String> = opts.extensions.iter().map(|e| e.to_lowercase()).collect();
    let mut out = Vec::new();
    let mut warnings = Vec::new();

    for (ri, root) in roots.iter().enumerate() {
        let walker = WalkDir::new(root).follow_links(false).into_iter().filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            if !opts.hidden && name.starts_with('.') {
                return false;
            }
            if e.file_type().is_dir() {
                // Folders used as a dupehunt quarantine are never rescanned.
                if e.path().join(QUARANTINE_MARKER).exists() {
                    return false;
                }
                if let Some(ex) = &exclude {
                    if let Ok(rel) = e.path().strip_prefix(root) {
                        if matches(ex, rel) {
                            return false;
                        }
                    }
                }
            }
            true
        });
        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    warnings.push(format!("skipped: {e}"));
                    continue;
                }
            };
            // walkdir reports the link itself when follow_links is false.
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let rel = path.strip_prefix(root).unwrap_or(path);
            if let Some(ex) = &exclude {
                if matches(ex, rel) {
                    continue;
                }
            }
            if let Some(inc) = &include {
                if !matches(inc, rel) {
                    continue;
                }
            }
            if !exts.is_empty() {
                let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                if !exts.contains(&ext) {
                    continue;
                }
            }
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(e) => {
                    warnings.push(format!("{}: {e}", path.display()));
                    continue;
                }
            };
            let size = meta.len();
            if size < opts.min_size || opts.max_size.is_some_and(|m| size > m) {
                continue;
            }
            out.push(FileEntry {
                path: path.to_path_buf(),
                root: ri,
                size,
                mtime_ns: mtime_ns(&meta),
                file_id: file_id(&meta),
            });
        }
    }
    // The same file may be reached via overlapping roots; keep one.
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    Ok((out, warnings))
}

/// Collapse entries that are already hard links of each other (same inode):
/// they take no extra space, so they are not duplicates worth reporting.
pub fn collapse_hardlinks(entries: Vec<FileEntry>) -> Vec<FileEntry> {
    let mut seen = std::collections::HashSet::new();
    entries
        .into_iter()
        .filter(|e| match e.file_id {
            Some(id) => seen.insert(id),
            None => true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn filters_hidden_globs_and_size() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        fs::create_dir_all(r.join("sub/node_modules")).unwrap();
        fs::write(r.join("a.txt"), b"hello").unwrap();
        fs::write(r.join(".hidden.txt"), b"hello").unwrap();
        fs::write(r.join("sub/b.log"), b"hello").unwrap();
        fs::write(r.join("sub/node_modules/c.txt"), b"hello").unwrap();
        fs::write(r.join("tiny.txt"), b"x").unwrap();
        let opts = ScanOptions {
            exclude: vec!["node_modules".into()],
            include: vec!["*.txt".into(), "*.log".into()],
            min_size: 2,
            ..Default::default()
        };
        let (files, _) = scan(&[r.to_path_buf()], &opts).unwrap();
        let names: Vec<String> = files.iter().map(|f| f.path.file_name().unwrap().to_string_lossy().into()).collect();
        assert_eq!(names, vec!["a.txt", "b.log"]);

        let opts2 = ScanOptions { hidden: true, ..Default::default() };
        let (files2, _) = scan(&[r.to_path_buf()], &opts2).unwrap();
        assert!(files2.iter().any(|f| f.path.ends_with(".hidden.txt")));
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinks() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("real.txt"), b"data").unwrap();
        std::os::unix::fs::symlink(d.path().join("real.txt"), d.path().join("link.txt")).unwrap();
        let (files, _) = scan(&[d.path().to_path_buf()], &ScanOptions::default()).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].path.ends_with("real.txt"));
    }
}
