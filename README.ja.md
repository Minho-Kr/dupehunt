[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# Dupehunt — 重複ファイルとよく似た写真を見つけ、元に戻せる形で安全に整理

Dupehunt は高速でクロスプラットフォームなコマンドライン重複ファイル検出ツールです。まずサイズで候補を絞り込み、次にファイル先頭と末尾 64 KiB の部分ハッシュで選別し、最後にだけファイル全体を読み込みます（BLAKE3、並列処理）。リサイズや再圧縮、わずかなトリミングをした「見た目がよく似た」画像も検出し、単一ファイルの HTML ページで確認できます。バイト単位で同一の重複ファイルは、いつでも元に戻せる方法で整理します。

## 注目機能

1. **同一バイトだけでなく、似ている画像も。** 知覚ハッシュ（2 次元 DCT による pHash、または dHash）をハミング距離のしきい値で比較します。`--html report.html` を指定すると、サムネイルを横に並べた自己完結型のページを 1 つ書き出します（サムネイルは base64 で埋め込み）。各画像の解像度・ファイルサイズ・距離を表示し、最も解像度の高いコピーを基準画像として示します。
2. **元に戻せる安全な整理。** `--action quarantine` は余分なコピーを相対パスを保ったまま隔離フォルダへ移動し、`--action hardlink` はコピーを残す 1 ファイルへのハードリンクに置き換えます。残すコピーは `--keep newest|oldest|shortest-path|path-prefix` で選びます。すべての変更は JSON ジャーナルに記録され、`dupehunt undo journal.json` で元に戻せます。ファイルを削除することはなく、既定の動作はレポートのみです。
3. **大規模ライブラリ向けハッシュキャッシュ。** `--cache hashes.json` はパス＋サイズ＋更新日時をキーにハッシュを保存します。変更のない写真ライブラリを再スキャンすると、読み込みとデコードをすべて省略します（私たちのテストでは大きな JPEG 66 枚で 3.6 秒 → 0.01 秒）。

## 機能

- 処理の流れ：サイズ → 部分ハッシュ（先頭＋末尾 64 KiB）→ 全体の BLAKE3 ハッシュ、rayon で並列化
- シンボリックリンクはたどらず、すでに互いのハードリンクであるファイルは重複として報告しません
- `--include` / `--exclude` グロブ（複数指定可、相対パスまたはファイル名に一致、除外フォルダは探索しない）
- `--min-size`、`--max-size`、`--hidden`、`--threads`
- stderr への進捗表示（stderr が端末でない場合や `--quiet` 指定時は自動でオフ）
- グループ表・JSON・CSV で出力（`--format`）、標準出力またはファイルへ（`--output`）
- 整理操作と undo の両方で `--dry-run` に対応
- ファイルを変更する前に、スキャン後にサイズと更新日時が変わっていないか確認します
- 隔離フォルダにはマーカーファイルが置かれ、以降のスキャンでは除外されます
- 類似画像の検出は JPEG、PNG、GIF、BMP、WebP、TIFF に対応

## インストール

```sh
cargo build --release
# バイナリ: target/release/dupehunt   （Windows では dupehunt.exe）
```

## 使い方

同一の重複ファイルを報告（何も変更しません）：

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

フィルター、出力形式、キャッシュ：

```sh
dupehunt scan ~/Music -i "*.mp3" -i "*.flac" --min-size 1000000 -f csv -o dupes.csv
dupehunt scan ~/code -e node_modules -e target -f json
dupehunt scan /photos --cache ~/.dupehunt-cache.json      # 2 回目はほぼ一瞬
```

よく似た写真を探して確認ページを作る：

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

より高速な勾配ハッシュを使うには `--algo dhash`、判定を厳しく／緩くするには `-t/--threshold`（0〜64 ビット、既定値 10）を指定します。

同一の重複ファイルを整理し、元に戻す：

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
dupehunt scan lib --action hardlink --keep oldest --journal j2.json   # 同じディスク内のみ
dupehunt undo j2.json                                                 # 各パスに独立したコピーを戻します
```

注意：ハードリンクは同じファイルシステム内でしか作れず、リンクされたパスは権限と所有者を共有します。類似画像のグループは確認用で、整理操作はバイト単位で同一のファイルにのみ適用されます。

## ライセンス

[Apache License 2.0](LICENSE-APACHE) または [MIT License](LICENSE-MIT) のいずれかを選んで利用できます。
