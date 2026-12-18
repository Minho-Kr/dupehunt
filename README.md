[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# Dupehunt — find duplicate files and look-alike photos, then clean up safely with undo

Dupehunt is a fast, cross-platform command-line duplicate finder. It narrows candidates by size, then by a partial hash of the first and last 64 KiB, and only then reads whole files (BLAKE3, in parallel). It also finds *visually similar* images (resized, re-compressed, slightly cropped), lets you review them in a single-file HTML page, and can tidy up exact duplicates in ways that are always reversible.

## Killer features

1. **Similar images, not just identical bytes.** Perceptual hashes (pHash via a 2-D DCT, or dHash) are compared with a Hamming-distance threshold. `--html report.html` writes one self-contained page with side-by-side thumbnails (base64-embedded), the resolution, file size and distance of every image, and the highest-resolution copy marked as the reference.
2. **Safe actions with undo.** `--action quarantine` moves extra copies into a folder that mirrors their relative paths; `--action hardlink` replaces copies with hard links to one kept file. You choose the copy to keep with `--keep newest|oldest|shortest-path|path-prefix`. Every change is written to a JSON journal, and `dupehunt undo journal.json` puts everything back. Nothing is ever deleted, and the default is report-only.
3. **Hash cache for big libraries.** `--cache hashes.json` stores hashes keyed by path + size + modification time. Re-scanning an unchanged photo library skips all reading and decoding (66 large JPEGs: 3.6 s → 0.01 s in our test).

## Features

- Pipeline: size → partial hash (first + last 64 KiB) → full BLAKE3 hash, parallelised with rayon
- Symbolic links are never followed; files that are already hard links of each other are not reported again
- `--include` / `--exclude` globs (repeatable, match the relative path or the file name; excluded folders are pruned)
- `--min-size`, `--max-size`, `--hidden`, `--threads`
- Progress line on stderr (automatically off when stderr is not a terminal, or with `--quiet`)
- Output as a grouped table, JSON or CSV (`--format`), to stdout or a file (`--output`)
- `--dry-run` for actions and for undo
- Before changing a file, Dupehunt checks that its size and modification time are unchanged since the scan
- Quarantine folders carry a marker file, so later scans skip them
- Reads JPEG, PNG, GIF, BMP, WebP and TIFF for similar-image detection

## Install

```sh
cargo build --release
# binary: target/release/dupehunt   (dupehunt.exe on Windows)
```

## Usage

Report exact duplicates (nothing is changed):

```text
$ dupehunt scan ~/Pictures/lib
found 13 files
Group 1 · 3 files × 2.9 MiB · 5.7 MiB reclaimable · blake3 ec372780e01ddc90
  /home/me/Pictures/lib/2023/video.mp4
  /home/me/Pictures/lib/backup/old/video.mp4
  /home/me/Pictures/lib/backup/video (copy).mp4

Group 2 · 2 files × 33.4 KiB · 33.4 KiB reclaimable · blake3 40db918156efcb68
  /home/me/Pictures/lib/2023/beach.jpg
  /home/me/Pictures/lib/backup/beach.jpg

13 files scanned · 3 duplicate groups · 4 redundant files · 5.8 MiB reclaimable
```

Filters, formats and the cache:

```sh
dupehunt scan ~/Music -i "*.mp3" -i "*.flac" --min-size 1000000 -f csv -o dupes.csv
dupehunt scan ~/code -e node_modules -e target -f json
dupehunt scan /photos --cache ~/.dupehunt-cache.json      # second run is near-instant
```

Find look-alike photos and open the review page:

```text
$ dupehunt similar ~/Pictures/lib --html similar.html
Group 1 · 4 images · max distance 0
  d=0   1200×800   102.4 KiB  /home/me/Pictures/lib/2024/trip/beach.png
  d=0   1200×800    33.4 KiB  /home/me/Pictures/lib/2023/beach.jpg
  d=0   1200×800    33.4 KiB  /home/me/Pictures/lib/backup/beach.jpg
  d=0    600×400     8.7 KiB  /home/me/Pictures/lib/2024/trip/beach_small.jpg

Group 2 · 2 images · max distance 2
  d=0   1200×800    32.4 KiB  /home/me/Pictures/lib/2023/forest.jpg
  d=2   1180×780    27.8 KiB  /home/me/Pictures/lib/backup/forest_cropped.jpg

2 groups of similar images
HTML review page written to similar.html
```

Use `--algo dhash` for the faster gradient hash and `-t/--threshold` (0–64 bits, default 10) to make matching stricter or looser.

Clean up exact duplicates, then undo:

```text
$ dupehunt scan lib --action quarantine --quarantine-dir ~/dupes-q --keep path-prefix --prefix lib/2023 --dry-run
...
[dry-run] quarantine /home/me/lib/backup/beach.jpg -> /home/me/dupes-q/backup/beach.jpg
[dry-run] would process 4 files (5.8 MiB), 0 skipped

$ dupehunt scan lib --action quarantine --quarantine-dir ~/dupes-q --keep path-prefix --prefix lib/2023 --journal j1.json
...
4 files processed (5.8 MiB freed), 0 skipped. Undo with: dupehunt undo j1.json

$ dupehunt undo j1.json
restore /home/me/dupes-q/backup/notes.txt -> /home/me/lib/backup/notes.txt
...
4/4 entries restored
```

```sh
dupehunt scan lib --action hardlink --keep oldest --journal j2.json   # same disk only
dupehunt undo j2.json                                                 # gives each path its own copy again
```

Notes: hard links work only within one file system, and linked paths share permissions and ownership. Similar-image groups are for review only; actions apply to byte-identical files.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any contribution you submit for inclusion in this project, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
