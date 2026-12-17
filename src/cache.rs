use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::scan::FileEntry;

/// Cached hashes for one file. Valid only while size and mtime match.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CacheEntry {
    pub size: u64,
    pub mtime_ns: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dhash: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phash: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dims: Option<(u32, u32)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    entries: HashMap<String, CacheEntry>,
}

/// Hash cache keyed by absolute path + size + mtime, stored as JSON.
#[derive(Debug, Default)]
pub struct HashCache {
    path: Option<PathBuf>,
    entries: HashMap<String, CacheEntry>,
    dirty: bool,
}

pub fn key(p: &Path) -> String {
    if p.is_absolute() {
        p.to_string_lossy().into_owned()
    } else {
        std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().into_owned()
    }
}

impl HashCache {
    /// A cache that never stores anything (used when --cache is not given).
    pub fn disabled() -> Self {
        HashCache::default()
    }

    pub fn load(path: &Path) -> Result<Self> {
        let entries = if path.exists() {
            let data = std::fs::read(path).with_context(|| format!("reading cache {}", path.display()))?;
            match serde_json::from_slice::<CacheFile>(&data) {
                Ok(f) if f.version == 1 => f.entries,
                _ => {
                    eprintln!("warning: cache {} unreadable or old version, starting fresh", path.display());
                    HashMap::new()
                }
            }
        } else {
            HashMap::new()
        };
        Ok(HashCache { path: Some(path.to_path_buf()), entries, dirty: false })
    }

    /// Return the cached entry if it is still valid for this file.
    pub fn get(&self, f: &FileEntry) -> Option<&CacheEntry> {
        self.path.as_ref()?;
        let e = self.entries.get(&key(&f.path))?;
        (e.size == f.size && e.mtime_ns == f.mtime_ns).then_some(e)
    }

    /// Merge new information about a file into the cache.
    pub fn update(&mut self, f: &FileEntry, upd: impl FnOnce(&mut CacheEntry)) {
        if self.path.is_none() {
            return;
        }
        let e = self.entries.entry(key(&f.path)).or_default();
        if e.size != f.size || e.mtime_ns != f.mtime_ns {
            *e = CacheEntry { size: f.size, mtime_ns: f.mtime_ns, ..Default::default() };
        }
        upd(e);
        self.dirty = true;
    }

    pub fn save(&self) -> Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        if !self.dirty {
            return Ok(());
        }
        // Drop entries for files that no longer exist so the cache does not grow forever.
        let entries: HashMap<String, CacheEntry> =
            self.entries.iter().filter(|(k, _)| Path::new(k).exists()).map(|(k, v)| (k.clone(), v.clone())).collect();
        let data = serde_json::to_vec(&CacheFile { version: 1, entries })?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
