[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# Dupehunt — 중복 파일과 비슷한 사진을 찾고, 되돌릴 수 있게 안전하게 정리해요

Dupehunt는 빠르고 여러 운영체제에서 동작하는 명령줄 중복 파일 탐색기예요. 먼저 크기로 후보를 좁히고, 다음으로 파일 앞뒤 64 KiB의 부분 해시로 거른 뒤, 마지막에만 파일 전체를 읽어요(BLAKE3, 병렬 처리). 크기를 바꾸거나 다시 압축하거나 살짝 자른 *눈으로 보기에 비슷한* 이미지도 찾아 주고, 한 파일짜리 HTML 페이지에서 검토할 수 있게 해 줘요. 바이트까지 똑같은 중복 파일은 언제든 되돌릴 수 있는 방식으로 정리해요.

## 핵심 기능

1. **똑같은 바이트뿐 아니라 비슷한 이미지까지.** 지각 해시(2차원 DCT 기반 pHash 또는 dHash)를 해밍 거리 임계값으로 비교해요. `--html report.html`을 주면 썸네일을 나란히 보여 주는 독립형 페이지 한 개를 만들어요(썸네일은 base64로 내장). 각 이미지의 해상도, 파일 크기, 거리가 표시되고, 해상도가 가장 높은 사본이 기준 이미지로 표시돼요.
2. **되돌리기가 가능한 안전한 정리.** `--action quarantine`은 남는 사본을 상대 경로를 그대로 유지한 채 격리 폴더로 옮기고, `--action hardlink`는 사본을 남겨 둔 파일 하나를 가리키는 하드 링크로 바꿔요. 남길 사본은 `--keep newest|oldest|shortest-path|path-prefix`로 정해요. 모든 변경은 JSON 저널에 기록되고, `dupehunt undo journal.json`으로 전부 원래대로 돌려놓을 수 있어요. 어떤 파일도 삭제하지 않으며, 기본 동작은 보고만 하는 거예요.
3. **큰 라이브러리를 위한 해시 캐시.** `--cache hashes.json`은 경로 + 크기 + 수정 시각을 키로 해시를 저장해요. 바뀌지 않은 사진 라이브러리를 다시 스캔하면 읽기와 디코딩을 모두 건너뛰어요(저희 테스트에서 큰 JPEG 66장: 3.6초 → 0.01초).

## 기능

- 처리 단계: 크기 → 부분 해시(앞 + 뒤 64 KiB) → 전체 BLAKE3 해시, rayon으로 병렬 처리
- 심볼릭 링크는 따라가지 않고, 이미 서로 하드 링크인 파일은 중복으로 다시 보고하지 않아요
- `--include` / `--exclude` 글롭(여러 번 지정 가능, 상대 경로나 파일 이름과 비교, 제외한 폴더는 탐색하지 않음)
- `--min-size`, `--max-size`, `--hidden`, `--threads`
- stderr 진행 표시줄(stderr가 터미널이 아니거나 `--quiet`면 자동으로 꺼져요)
- 그룹별 표, JSON, CSV 출력(`--format`), 표준 출력이나 파일로(`--output`)
- 정리 작업과 되돌리기 모두 `--dry-run` 지원
- 파일을 바꾸기 전에 스캔 이후 크기와 수정 시각이 그대로인지 확인해요
- 격리 폴더에는 표시 파일이 들어가서 이후 스캔에서 건너뛰어요
- 비슷한 이미지 탐지는 JPEG, PNG, GIF, BMP, WebP, TIFF를 읽어요

## 설치

```sh
cargo build --release
# 실행 파일: target/release/dupehunt   (Windows에서는 dupehunt.exe)
```

## 사용법

똑같은 중복 파일 보고(아무것도 바꾸지 않아요):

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

필터, 출력 형식, 캐시:

```sh
dupehunt scan ~/Music -i "*.mp3" -i "*.flac" --min-size 1000000 -f csv -o dupes.csv
dupehunt scan ~/code -e node_modules -e target -f json
dupehunt scan /photos --cache ~/.dupehunt-cache.json      # 두 번째 실행은 거의 즉시 끝나요
```

비슷한 사진을 찾고 검토 페이지 만들기:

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

더 빠른 그래디언트 해시를 쓰려면 `--algo dhash`를, 비교를 더 엄격하게 또는 느슨하게 하려면 `-t/--threshold`(0–64비트, 기본값 10)를 써요.

똑같은 중복 파일을 정리하고 되돌리기:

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
dupehunt scan lib --action hardlink --keep oldest --journal j2.json   # 같은 디스크 안에서만 가능
dupehunt undo j2.json                                                 # 각 경로에 다시 독립된 사본을 만들어요
```

참고: 하드 링크는 같은 파일 시스템 안에서만 만들 수 있고, 링크된 경로들은 권한과 소유자를 공유해요. 비슷한 이미지 그룹은 검토용이며, 정리 작업은 바이트까지 똑같은 파일에만 적용돼요.

## 라이선스

[Apache License 2.0](LICENSE-APACHE)과 [MIT 라이선스](LICENSE-MIT) 중 원하는 쪽을 골라 쓸 수 있어요.
