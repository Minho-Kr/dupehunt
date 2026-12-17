//! Safe actions on exact duplicates (quarantine / hard link) with an undo journal.
//! Nothing is ever deleted: quarantine moves files, hard-linking replaces a copy
//! with a link to identical bytes, and both are recorded so `undo` can restore.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::dupes::DupGroup;
use crate::scan::FileEntry;
use crate::util::{mtime_ns, ns_to_system_time, unix_now};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Keep {
    Newest,
    Oldest,
    ShortestPath,
    PathPrefix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Report,
    Quarantine,
    Hardlink,
}

/// Pick the copy to keep. Returns None when the rule cannot decide (e.g. no
/// copy lies under the preferred prefix) — such groups are left untouched.
pub fn choose_keeper(files: &[FileEntry], rule: Keep, prefix: Option<&Path>) -> Option<usize> {
    let plen = |f: &FileEntry| f.path.as_os_str().len();
    let idx: Vec<usize> = (0..files.len()).collect();
    let best = |cands: &[usize], key: &dyn Fn(&FileEntry) -> i128| -> Option<usize> {
        cands.iter().copied().min_by(|&a, &b| {
            key(&files[a]).cmp(&key(&files[b])).then_with(|| files[a].path.cmp(&files[b].path))
        })
    };
    match rule {
        Keep::Newest => best(&idx, &|f| -(f.mtime_ns as i128)),
        Keep::Oldest => best(&idx, &|f| f.mtime_ns as i128),
        Keep::ShortestPath => best(&idx, &|f| plen(f) as i128),
        Keep::PathPrefix => {
            let prefix = prefix?;
            let under: Vec<usize> = idx.into_iter().filter(|&i| files[i].path.starts_with(prefix)).collect();
            best(&under, &|f| plen(f) as i128)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEntry {
    /// "quarantine" or "hardlink"
    pub op: String,
    pub original: PathBuf,
    /// Where the file was moved (quarantine) — None for hardlink.
    #[serde(default)]
    pub moved_to: Option<PathBuf>,
    /// The copy that was kept.
    pub keeper: PathBuf,
    pub size: u64,
    pub mtime_ns: i64,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Journal {
    pub tool: String,
    pub version: u32,
    pub created_unix: u64,
    pub action: Action,
    pub entries: Vec<JournalEntry>,
}

impl Journal {
    pub fn new(action: Action) -> Self {
        Journal { tool: "dupehunt".into(), version: 1, created_unix: unix_now(), action, entries: vec![] }
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self> {
        let j: Journal = serde_json::from_slice(&fs::read(path).with_context(|| format!("reading {}", path.display()))?)
            .context("not a dupehunt journal")?;
        if j.tool != "dupehunt" {
            bail!("not a dupehunt journal");
        }
        Ok(j)
    }
}

pub struct ActionConfig<'a> {
    pub action: Action,
    pub keep: Keep,
    pub prefix: Option<&'a Path>,
    pub quarantine_dir: Option<&'a Path>,
    pub roots: &'a [PathBuf],
    pub dry_run: bool,
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub done: usize,
    pub skipped: usize,
    pub bytes: u64,
    pub messages: Vec<String>,
}

fn root_label(roots: &[PathBuf], i: usize) -> PathBuf {
    if roots.len() == 1 {
        return PathBuf::new();
    }
    let name = roots[i].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "root".into());
    PathBuf::from(format!("{}-{}", i + 1, name))
}

/// Destination inside the quarantine folder that mirrors the file's path
/// relative to its scan root.
pub fn quarantine_target(qdir: &Path, roots: &[PathBuf], f: &FileEntry) -> PathBuf {
    let rel = f.path.strip_prefix(&roots[f.root]).unwrap_or(&f.path);
    let rel: PathBuf = rel.components().filter(|c| matches!(c, std::path::Component::Normal(_))).collect();
    let mut dest = qdir.join(root_label(roots, f.root)).join(rel);
    let mut n = 1;
    while dest.exists() {
        let name = f.path.file_name().unwrap_or_default().to_string_lossy();
        dest.set_file_name(format!("{name}.dupehunt-{n}"));
        n += 1;
    }
    dest
}

/// Move a file, falling back to copy + remove across filesystems.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to).with_context(|| format!("copying {} -> {}", from.display(), to.display()))?;
    if let Ok(m) = fs::metadata(from) {
        if let Ok(t) = m.modified() {
            if let Ok(f) = fs::File::options().write(true).open(to) {
                let _ = f.set_modified(t);
            }
        }
    }
    fs::remove_file(from)?;
    Ok(())
}

fn tmp_sibling(p: &Path) -> PathBuf {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    p.with_file_name(format!(".{name}.dupehunt-tmp-{}", std::process::id()))
}

fn unchanged(f: &FileEntry) -> bool {
    fs::symlink_metadata(&f.path).map(|m| m.is_file() && m.len() == f.size && mtime_ns(&m) == f.mtime_ns).unwrap_or(false)
}

/// Apply the action to every group, appending to `journal` as it goes.
pub fn apply(groups: &[DupGroup], cfg: &ActionConfig, journal: &mut Journal, journal_path: Option<&Path>) -> Outcome {
    let mut out = Outcome::default();
    for g in groups {
        let Some(k) = choose_keeper(&g.files, cfg.keep, cfg.prefix) else {
            out.skipped += g.files.len() - 1;
            out.messages.push(format!("skip group {}: no copy matches the keep rule", &g.hash[..12]));
            continue;
        };
        let keeper = &g.files[k];
        for (i, f) in g.files.iter().enumerate() {
            if i == k {
                continue;
            }
            if !unchanged(f) || !unchanged(keeper) {
                out.skipped += 1;
                out.messages.push(format!("skip {}: changed since scan", f.path.display()));
                continue;
            }
            let res = match cfg.action {
                Action::Report => Ok(None),
                Action::Quarantine => {
                    let qdir = cfg.quarantine_dir.expect("quarantine dir required");
                    let dest = quarantine_target(qdir, cfg.roots, f);
                    out.messages.push(format!("quarantine {} -> {}", f.path.display(), dest.display()));
                    if cfg.dry_run { Ok(None) } else { move_file(&f.path, &dest).map(|_| Some(Some(dest))) }
                }
                Action::Hardlink => {
                    out.messages.push(format!("hardlink {} => {}", f.path.display(), keeper.path.display()));
                    if cfg.dry_run {
                        Ok(None)
                    } else {
                        let tmp = tmp_sibling(&f.path);
                        fs::hard_link(&keeper.path, &tmp)
                            .and_then(|_| fs::rename(&tmp, &f.path))
                            .map_err(|e| {
                                let _ = fs::remove_file(&tmp);
                                anyhow::anyhow!("cannot hard link (different filesystem?): {e}")
                            })
                            .map(|_| Some(None))
                    }
                }
            };
            match res {
                Ok(Some(moved_to)) => {
                    out.done += 1;
                    out.bytes += f.size;
                    journal.entries.push(JournalEntry {
                        op: if cfg.action == Action::Hardlink { "hardlink".into() } else { "quarantine".into() },
                        original: f.path.clone(),
                        moved_to,
                        keeper: keeper.path.clone(),
                        size: f.size,
                        mtime_ns: f.mtime_ns,
                        hash: g.hash.clone(),
                    });
                    if journal.entries.len().is_multiple_of(50) {
                        if let Some(p) = journal_path {
                            let _ = journal.save(p);
                        }
                    }
                }
                Ok(None) => {
                    if cfg.dry_run {
                        out.done += 1;
                        out.bytes += f.size;
                    }
                }
                Err(e) => {
                    out.skipped += 1;
                    out.messages.push(format!("error {}: {e:#}", f.path.display()));
                }
            }
        }
    }
    out
}

fn restore_mtime(p: &Path, ns: i64) {
    if let Ok(f) = fs::File::options().write(true).open(p) {
        let _ = f.set_modified(ns_to_system_time(ns));
    }
}

/// Reverse every journal entry (newest first). Returns (restored, messages).
pub fn undo(journal: &Journal, dry_run: bool) -> (usize, Vec<String>) {
    let mut restored = 0;
    let mut msgs = Vec::new();
    for e in journal.entries.iter().rev() {
        let r: Result<()> = (|| {
            match e.op.as_str() {
                "quarantine" => {
                    let from = e.moved_to.as_ref().context("journal entry lacks moved_to")?;
                    if e.original.exists() {
                        bail!("{} already exists, not overwriting", e.original.display());
                    }
                    if !from.exists() {
                        bail!("{} is missing from quarantine", from.display());
                    }
                    msgs.push(format!("restore {} -> {}", from.display(), e.original.display()));
                    if !dry_run {
                        move_file(from, &e.original)?;
                    }
                }
                "hardlink" => {
                    let src = if e.keeper.exists() { &e.keeper } else { &e.original };
                    if !src.exists() {
                        bail!("neither {} nor {} exists", e.keeper.display(), e.original.display());
                    }
                    msgs.push(format!("unlink {} (restore independent copy)", e.original.display()));
                    if !dry_run {
                        let tmp = tmp_sibling(&e.original);
                        if let Some(parent) = e.original.parent() {
                            fs::create_dir_all(parent)?;
                        }
                        fs::copy(src, &tmp)?;
                        fs::rename(&tmp, &e.original)?;
                        restore_mtime(&e.original, e.mtime_ns);
                    }
                }
                other => bail!("unknown op {other}"),
            }
            Ok(())
        })();
        match r {
            Ok(()) => restored += 1,
            Err(err) => msgs.push(format!("error: {err:#}")),
        }
    }
    (restored, msgs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::HashCache;
    use crate::dupes::find_duplicates;
    use crate::scan::{scan, ScanOptions};

    fn fe(p: &str, mtime: i64) -> FileEntry {
        FileEntry { path: PathBuf::from(p), root: 0, size: 1, mtime_ns: mtime, file_id: None }
    }

    #[test]
    fn keep_rules() {
        let files = vec![fe("/a/long/path/x", 5), fe("/b/x", 9), fe("/master/deep/x", 1)];
        assert_eq!(choose_keeper(&files, Keep::Newest, None), Some(1));
        assert_eq!(choose_keeper(&files, Keep::Oldest, None), Some(2));
        assert_eq!(choose_keeper(&files, Keep::ShortestPath, None), Some(1));
        assert_eq!(choose_keeper(&files, Keep::PathPrefix, Some(Path::new("/master"))), Some(2));
        assert_eq!(choose_keeper(&files, Keep::PathPrefix, Some(Path::new("/nope"))), None);
    }

    fn setup() -> (tempfile::TempDir, PathBuf, Vec<DupGroup>) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("lib");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("keep.dat"), b"payload-123").unwrap();
        fs::write(root.join("a/b/copy.dat"), b"payload-123").unwrap();
        fs::write(root.join("a/copy2.dat"), b"payload-123").unwrap();
        let (files, _) = scan(std::slice::from_ref(&root), &ScanOptions { min_size: 1, ..Default::default() }).unwrap();
        let (groups, _) = find_duplicates(files, &mut HashCache::disabled(), false, &mut vec![]);
        (d, root, groups)
    }

    #[test]
    fn quarantine_then_undo_restores() {
        let (d, root, groups) = setup();
        let q = d.path().join("quarantine");
        let roots = vec![root.clone()];
        let cfg = ActionConfig {
            action: Action::Quarantine,
            keep: Keep::ShortestPath,
            prefix: None,
            quarantine_dir: Some(&q),
            roots: &roots,
            dry_run: false,
        };
        let mut j = Journal::new(Action::Quarantine);
        let out = apply(&groups, &cfg, &mut j, None);
        assert_eq!(out.done, 2);
        assert!(root.join("keep.dat").exists());
        assert!(!root.join("a/b/copy.dat").exists());
        assert!(q.join("a/b/copy.dat").exists(), "relative path kept");
        let jp = d.path().join("j.json");
        j.save(&jp).unwrap();
        let (n, _) = undo(&Journal::load(&jp).unwrap(), false);
        assert_eq!(n, 2);
        assert_eq!(fs::read(root.join("a/b/copy.dat")).unwrap(), b"payload-123");
        assert!(!q.join("a/b/copy.dat").exists());
    }

    #[cfg(unix)]
    #[test]
    fn hardlink_then_undo_breaks_links() {
        use std::os::unix::fs::MetadataExt;
        let (_d, root, groups) = setup();
        let roots = vec![root.clone()];
        let cfg = ActionConfig {
            action: Action::Hardlink,
            keep: Keep::ShortestPath,
            prefix: None,
            quarantine_dir: None,
            roots: &roots,
            dry_run: false,
        };
        let mut j = Journal::new(Action::Hardlink);
        let out = apply(&groups, &cfg, &mut j, None);
        assert_eq!(out.done, 2);
        let ino = |p: &str| fs::metadata(root.join(p)).unwrap().ino();
        assert_eq!(ino("keep.dat"), ino("a/b/copy.dat"));
        assert_eq!(fs::metadata(root.join("keep.dat")).unwrap().nlink(), 3);
        let (n, _) = undo(&j, false);
        assert_eq!(n, 2);
        assert_ne!(ino("keep.dat"), ino("a/b/copy.dat"));
        assert_eq!(fs::read(root.join("a/copy2.dat")).unwrap(), b"payload-123");
    }

    #[test]
    fn dry_run_changes_nothing() {
        let (d, root, groups) = setup();
        let q = d.path().join("q");
        let roots = vec![root.clone()];
        let cfg = ActionConfig {
            action: Action::Quarantine,
            keep: Keep::Newest,
            prefix: None,
            quarantine_dir: Some(&q),
            roots: &roots,
            dry_run: true,
        };
        let mut j = Journal::new(Action::Quarantine);
        let out = apply(&groups, &cfg, &mut j, None);
        assert_eq!(out.done, 2);
        assert!(j.entries.is_empty());
        assert!(!q.exists());
        assert!(root.join("a/b/copy.dat").exists());
    }
}
