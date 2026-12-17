use serde::Serialize;
use std::fmt::Write as _;

use crate::dupes::{DupGroup, Stats};
use crate::similar::SimilarGroup;
use crate::util::{csv_field, human_bytes};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    Table,
    Json,
    Csv,
}

#[derive(Serialize)]
struct JsonGroup<'a> {
    id: usize,
    size: u64,
    hash: &'a str,
    wasted: u64,
    files: Vec<String>,
}

#[derive(Serialize)]
struct JsonReport<'a> {
    summary: Summary,
    stats: &'a Stats,
    groups: Vec<JsonGroup<'a>>,
}

#[derive(Serialize)]
pub struct Summary {
    pub groups: usize,
    pub duplicate_files: usize,
    pub reclaimable_bytes: u64,
}

pub fn summarize(groups: &[DupGroup]) -> Summary {
    Summary {
        groups: groups.len(),
        duplicate_files: groups.iter().map(|g| g.files.len() - 1).sum(),
        reclaimable_bytes: groups.iter().map(|g| g.wasted()).sum(),
    }
}

pub fn render_dupes(groups: &[DupGroup], stats: &Stats, fmt: Format, keepers: Option<&[Option<usize>]>) -> String {
    let mut s = String::new();
    match fmt {
        Format::Table => {
            for (i, g) in groups.iter().enumerate() {
                let _ = writeln!(
                    s,
                    "Group {} · {} files × {} · {} reclaimable · blake3 {}",
                    i + 1,
                    g.files.len(),
                    human_bytes(g.size),
                    human_bytes(g.wasted()),
                    &g.hash[..16]
                );
                let k = keepers.and_then(|k| k[i]);
                for (fi, f) in g.files.iter().enumerate() {
                    let mark = match k {
                        Some(ki) if ki == fi => "keep ",
                        Some(_) => "dup  ",
                        None => "",
                    };
                    let _ = writeln!(s, "  {mark}{}", f.path.display());
                }
                s.push('\n');
            }
            let sum = summarize(groups);
            let _ = writeln!(
                s,
                "{} files scanned · {} duplicate groups · {} redundant files · {} reclaimable",
                stats.files_scanned,
                sum.groups,
                sum.duplicate_files,
                human_bytes(sum.reclaimable_bytes)
            );
        }
        Format::Json => {
            let r = JsonReport {
                summary: summarize(groups),
                stats,
                groups: groups
                    .iter()
                    .enumerate()
                    .map(|(i, g)| JsonGroup {
                        id: i + 1,
                        size: g.size,
                        hash: &g.hash,
                        wasted: g.wasted(),
                        files: g.files.iter().map(|f| f.path.to_string_lossy().into_owned()).collect(),
                    })
                    .collect(),
            };
            s = serde_json::to_string_pretty(&r).unwrap_or_default();
            s.push('\n');
        }
        Format::Csv => {
            s.push_str("group,size_bytes,hash,path\n");
            for (i, g) in groups.iter().enumerate() {
                for f in &g.files {
                    let _ = writeln!(s, "{},{},{},{}", i + 1, g.size, g.hash, csv_field(&f.path.to_string_lossy()));
                }
            }
        }
    }
    s
}

pub fn render_similar(groups: &[SimilarGroup], fmt: Format) -> String {
    let mut s = String::new();
    match fmt {
        Format::Table => {
            for (i, g) in groups.iter().enumerate() {
                let _ = writeln!(s, "Group {} · {} images · max distance {}", i + 1, g.images.len(), g.max_distance);
                for img in &g.images {
                    let _ = writeln!(
                        s,
                        "  d={:<2} {:>5}×{:<5} {:>9}  {}",
                        img.distance,
                        img.width,
                        img.height,
                        human_bytes(img.size),
                        img.path.display()
                    );
                }
                s.push('\n');
            }
            let _ = writeln!(s, "{} groups of similar images", groups.len());
        }
        Format::Json => {
            s = serde_json::to_string_pretty(&serde_json::json!({ "groups": groups })).unwrap_or_default();
            s.push('\n');
        }
        Format::Csv => {
            s.push_str("group,distance,width,height,size_bytes,hash,path\n");
            for (i, g) in groups.iter().enumerate() {
                for img in &g.images {
                    let _ = writeln!(
                        s,
                        "{},{},{},{},{},{},{}",
                        i + 1,
                        img.distance,
                        img.width,
                        img.height,
                        img.size,
                        img.hash,
                        csv_field(&img.path.to_string_lossy())
                    );
                }
            }
        }
    }
    s
}
