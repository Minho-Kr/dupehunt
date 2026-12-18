[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# Dupehunt — 查找重复文件和相似照片，并以可撤销的方式安全清理

Dupehunt 是一款快速、跨平台的命令行重复文件查找工具。它先按大小缩小候选范围，再用文件开头和结尾各 64 KiB 的部分哈希筛选，最后才读取整个文件（BLAKE3，并行处理）。它还能找出“看起来相似”的图片（缩放过、重新压缩过或轻微裁剪过），并让你在单文件 HTML 页面中查看。对于字节完全相同的重复文件，它会用始终可以撤销的方式进行整理。

## 核心亮点

1. **不只是相同字节，还能找相似图片。** 使用感知哈希（基于二维 DCT 的 pHash，或 dHash），按汉明距离阈值比较。`--html report.html` 会生成一个自包含页面，并排显示缩略图（以 base64 内嵌），列出每张图片的分辨率、文件大小和距离，并把分辨率最高的副本标为参考图。
2. **可撤销的安全操作。** `--action quarantine` 会把多余的副本移到隔离文件夹并保留其相对路径；`--action hardlink` 会把副本替换为指向保留文件的硬链接。通过 `--keep newest|oldest|shortest-path|path-prefix` 选择保留哪一份。每次变更都会写入 JSON 日志，`dupehunt undo journal.json` 可以全部恢复。工具从不删除文件，默认只输出报告。
3. **面向大型图库的哈希缓存。** `--cache hashes.json` 以路径 + 大小 + 修改时间为键保存哈希。重新扫描未改动的照片库时，会跳过所有读取和解码（我们的测试中 66 张大 JPEG：3.6 秒 → 0.01 秒）。

## 功能

- 处理流程：大小 → 部分哈希（开头 + 结尾 64 KiB）→ 完整 BLAKE3 哈希，用 rayon 并行
- 从不跟随符号链接；已经互为硬链接的文件不会再被报告为重复
- `--include` / `--exclude` glob（可重复，匹配相对路径或文件名，被排除的文件夹不会被遍历）
- `--min-size`、`--max-size`、`--hidden`、`--threads`
- 在 stderr 显示进度（stderr 不是终端或使用 `--quiet` 时自动关闭）
- 以分组表格、JSON 或 CSV 输出（`--format`），输出到标准输出或文件（`--output`）
- 整理操作和撤销都支持 `--dry-run`
- 修改文件前会检查其大小和修改时间自扫描以来没有变化
- 隔离文件夹中会放置标记文件，之后的扫描会跳过它
- 相似图片检测支持 JPEG、PNG、GIF、BMP、WebP 和 TIFF

## 安装

```sh
cargo build --release
# 可执行文件：target/release/dupehunt   （Windows 上为 dupehunt.exe）
```

## 用法

报告完全相同的重复文件（不做任何修改）：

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

过滤、输出格式和缓存：

```sh
dupehunt scan ~/Music -i "*.mp3" -i "*.flac" --min-size 1000000 -f csv -o dupes.csv
dupehunt scan ~/code -e node_modules -e target -f json
dupehunt scan /photos --cache ~/.dupehunt-cache.json      # 第二次运行几乎瞬间完成
```

查找相似照片并生成查看页面：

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

使用 `--algo dhash` 可切换到更快的梯度哈希；用 `-t/--threshold`（0–64 位，默认 10）让匹配更严格或更宽松。

整理完全相同的重复文件，然后撤销：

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
dupehunt scan lib --action hardlink --keep oldest --journal j2.json   # 仅限同一磁盘
dupehunt undo j2.json                                                 # 为每个路径重新生成独立副本
```

说明：硬链接只能在同一文件系统内创建，被链接的路径共享权限和所有者。相似图片分组仅用于查看，整理操作只作用于字节完全相同的文件。

## 许可证

可任选 [Apache License 2.0](LICENSE-APACHE) 或 [MIT License](LICENSE-MIT) 使用。
