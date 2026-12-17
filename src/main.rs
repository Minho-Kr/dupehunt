use anyhow::{bail, Result};
use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

use dupehunt::actions::{self, Action, ActionConfig, Journal, Keep};
use dupehunt::cache::HashCache;
use dupehunt::dupes::find_duplicates;
use dupehunt::imghash::Algo;
use dupehunt::report::{render_dupes, render_similar, Format};
use dupehunt::scan::{collapse_hardlinks, scan, ScanOptions};
use dupehunt::similar::{find_similar, html_report, IMAGE_EXTS};
use dupehunt::util::human_bytes;

#[derive(Parser)]
#[command(name = "dupehunt", version, about = "Fast duplicate file finder with similar-image detection and undoable actions")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Find byte-identical files (report only unless --action is given)
    Scan(ScanArgs),
    /// Find visually similar images with a perceptual hash
    Similar(SimilarArgs),
    /// Reverse a quarantine or hardlink run from its journal
    Undo {
        journal: PathBuf,
        /// Show what would be restored without touching files
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Args)]
struct Common {
    /// Folders to scan
    #[arg(required = true)]
    paths: Vec<PathBuf>,
    /// Only include files matching this glob (repeatable), e.g. "*.jpg"
    #[arg(long, short)]
    include: Vec<String>,
    /// Exclude files/folders matching this glob (repeatable), e.g. "node_modules"
    #[arg(long, short)]
    exclude: Vec<String>,
    /// Minimum file size in bytes
    #[arg(long, default_value_t = 1)]
    min_size: u64,
    /// Maximum file size in bytes
    #[arg(long)]
    max_size: Option<u64>,
    /// Include hidden files and folders (names starting with '.')
    #[arg(long)]
    hidden: bool,
    /// Hash cache file (keyed by path + size + mtime) for fast re-scans
    #[arg(long)]
    cache: Option<PathBuf>,
    /// Output format
    #[arg(long, short, value_enum, default_value = "table")]
    format: Format,
    /// Write the report to a file instead of stdout
    #[arg(long, short)]
    output: Option<PathBuf>,
    /// No progress output
    #[arg(long, short)]
    quiet: bool,
    /// Worker threads (default: all cores)
    #[arg(long)]
    threads: Option<usize>,
}

#[derive(Args)]
struct ScanArgs {
    #[command(flatten)]
    common: Common,
    /// What to do with duplicates. Default only reports.
    #[arg(long, value_enum, default_value = "report")]
    action: Action,
    /// Which copy of each group to keep
    #[arg(long, value_enum, default_value = "oldest")]
    keep: Keep,
    /// Preferred folder for --keep path-prefix
    #[arg(long)]
    prefix: Option<PathBuf>,
    /// Folder that receives quarantined copies (relative paths are kept)
    #[arg(long)]
    quarantine_dir: Option<PathBuf>,
    /// Undo journal path (default: dupehunt-journal-<time>.json)
    #[arg(long)]
    journal: Option<PathBuf>,
    /// Print the planned actions without changing anything
    #[arg(long)]
    dry_run: bool,
}

#[derive(Args)]
struct SimilarArgs {
    #[command(flatten)]
    common: Common,
    /// Perceptual hash algorithm
    #[arg(long, value_enum, default_value = "phash")]
    algo: Algo,
    /// Max Hamming distance (0-64) to call two images similar
    #[arg(long, short, default_value_t = 10)]
    threshold: u32,
    /// Write a self-contained HTML review page with thumbnails
    #[arg(long)]
    html: Option<PathBuf>,
}

fn emit(out: &Option<PathBuf>, text: &str) -> Result<()> {
    match out {
        Some(p) => {
            std::fs::write(p, text)?;
            eprintln!("report written to {}", p.display());
        }
        None => print!("{text}"),
    }
    Ok(())
}

type Prepared = (Vec<dupehunt::scan::FileEntry>, HashCache, Vec<String>, Vec<PathBuf>);

fn prepare(c: &Common, exts: Vec<String>) -> Result<Prepared> {
    if let Some(t) = c.threads {
        rayon::ThreadPoolBuilder::new().num_threads(t).build_global().ok();
    }
    let mut roots = Vec::new();
    for p in &c.paths {
        if !p.is_dir() {
            bail!("{} is not a folder", p.display());
        }
        // Absolute roots make journals and caches independent of the working directory.
        roots.push(std::fs::canonicalize(p)?);
    }
    let opts = ScanOptions {
        include: c.include.clone(),
        exclude: c.exclude.clone(),
        min_size: c.min_size,
        max_size: c.max_size,
        hidden: c.hidden,
        extensions: exts,
    };
    let (files, warnings) = scan(&roots, &opts)?;
    if !c.quiet {
        eprintln!("found {} files", files.len());
    }
    let cache = match &c.cache {
        Some(p) => HashCache::load(p)?,
        None => HashCache::disabled(),
    };
    Ok((collapse_hardlinks(files), cache, warnings, roots))
}

fn print_warnings(w: &[String], quiet: bool) {
    if w.is_empty() {
        return;
    }
    if quiet {
        eprintln!("{} warnings (run without --quiet to see them)", w.len());
    } else {
        for m in w.iter().take(20) {
            eprintln!("warning: {m}");
        }
        if w.len() > 20 {
            eprintln!("... and {} more warnings", w.len() - 20);
        }
    }
}

fn run_scan(a: ScanArgs) -> Result<()> {
    let c = &a.common;
    if a.action == Action::Quarantine && a.quarantine_dir.is_none() {
        bail!("--action quarantine needs --quarantine-dir <DIR>");
    }
    if a.keep == Keep::PathPrefix && a.prefix.is_none() {
        bail!("--keep path-prefix needs --prefix <DIR>");
    }
    // Absolute quarantine path so the journal works from any directory.
    let qdir = match &a.quarantine_dir {
        Some(q) => {
            std::fs::create_dir_all(q)?;
            std::fs::write(q.join(dupehunt::scan::QUARANTINE_MARKER), "files moved here by dupehunt; restore with `dupehunt undo <journal>`\n")?;
            Some(std::fs::canonicalize(q)?)
        }
        None => None,
    };
    let (mut files, mut cache, mut warnings, roots) = prepare(c, vec![])?;
    if let Some(q) = &qdir {
        // Never treat already-quarantined copies as fresh duplicates.
        files.retain(|f| !f.path.starts_with(q));
    }
    let (groups, stats) = find_duplicates(files, &mut cache, !c.quiet, &mut warnings);
    cache.save()?;
    if !c.quiet && c.cache.is_some() {
        eprintln!("cache: {} reused, {} entries stored", stats.cache_hits, cache.len());
    }
    let prefix = a.prefix.as_ref().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()));
    let keepers: Option<Vec<Option<usize>>> = (a.action != Action::Report)
        .then(|| groups.iter().map(|g| actions::choose_keeper(&g.files, a.keep, prefix.as_deref())).collect());
    emit(&c.output, &render_dupes(&groups, &stats, c.format, keepers.as_deref()))?;
    print_warnings(&warnings, c.quiet);

    if a.action == Action::Report {
        return Ok(());
    }
    let journal_path = a.journal.clone().unwrap_or_else(|| PathBuf::from(format!("dupehunt-journal-{}.json", dupehunt::util::unix_now())));
    let cfg = ActionConfig {
        action: a.action,
        keep: a.keep,
        prefix: prefix.as_deref(),
        quarantine_dir: qdir.as_deref(),
        roots: &roots,
        dry_run: a.dry_run,
    };
    let mut journal = Journal::new(a.action);
    let out = actions::apply(&groups, &cfg, &mut journal, if a.dry_run { None } else { Some(&journal_path) });
    for m in &out.messages {
        eprintln!("{}{m}", if a.dry_run { "[dry-run] " } else { "" });
    }
    if a.dry_run {
        eprintln!("[dry-run] would process {} files ({}), {} skipped", out.done, human_bytes(out.bytes), out.skipped);
    } else {
        journal.save(&journal_path)?;
        eprintln!(
            "{} files processed ({} freed), {} skipped. Undo with: dupehunt undo {}",
            out.done,
            human_bytes(out.bytes),
            out.skipped,
            journal_path.display()
        );
    }
    Ok(())
}

fn run_similar(a: SimilarArgs) -> Result<()> {
    let c = &a.common;
    if a.threshold > 64 {
        bail!("--threshold must be between 0 and 64");
    }
    let (files, mut cache, mut warnings, _roots) = prepare(c, IMAGE_EXTS.iter().map(|s| s.to_string()).collect())?;
    let groups = find_similar(files, a.algo, a.threshold, &mut cache, !c.quiet, &mut warnings);
    cache.save()?;
    emit(&c.output, &render_similar(&groups, c.format))?;
    if let Some(h) = &a.html {
        std::fs::write(h, html_report(&groups, a.algo, a.threshold))?;
        eprintln!("HTML review page written to {}", h.display());
    }
    print_warnings(&warnings, c.quiet);
    Ok(())
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Scan(a) => run_scan(a),
        Cmd::Similar(a) => run_similar(a),
        Cmd::Undo { journal, dry_run } => {
            let j = Journal::load(&journal)?;
            let (n, msgs) = actions::undo(&j, dry_run);
            for m in msgs {
                eprintln!("{}{m}", if dry_run { "[dry-run] " } else { "" });
            }
            eprintln!("{n}/{} entries {}", j.entries.len(), if dry_run { "would be restored" } else { "restored" });
            Ok(())
        }
    }
}
