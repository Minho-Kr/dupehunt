# Monetization — dupehunt

## English

**Who pays:** photographers and hobbyists with large photo libraries, people consolidating old backups and external drives, small offices and IT admins cleaning shared folders, and NAS owners who want to reclaim space without risk.

**Model:** free CLI (builds trust and word of mouth) + a paid **Dupehunt Pro** desktop app sold as a one-time license (for example on Gumroad, itch.io or the Microsoft Store). Optional GitHub Sponsors for the CLI.

**Suggested price:** USD 19–29 one-time for Pro (personal), USD 49 for a small-business license. Store and payment-platform fees vary and must be checked before setting the final price.

**Pro ideas:**
1. GUI review screen: the similar-image HTML report turned into an interactive app with keyboard picking, "keep this one" buttons and one-click quarantine/undo.
2. Scheduled scans of watched folders/NAS shares with a weekly "space you can reclaim" summary.
3. Extra matching: video near-duplicates (frame hashes), RAW + JPEG pair detection and EXIF-aware keep rules (keep highest resolution / camera original).

**To do before launch (your steps):**
- [ ] Push the private repo and tag v0.1.0.
- [ ] Build release binaries for Windows, macOS (Intel + Apple Silicon) and Linux; sign the Windows/macOS builds if you plan to sell them.
- [ ] Test on a real photo library and on Windows (hard links on NTFS, long paths).
- [ ] Decide the free vs Pro split and write a short EULA for the paid app.
- [ ] Create the Gumroad/itch.io/Microsoft Store listing; check their current fees and tax handling.
- [ ] Record a short demo (scan → HTML review → quarantine → undo) for the store page.
- [ ] Set up a support email and a simple landing page.

## 한국어

**누가 돈을 내나요:** 사진 라이브러리가 큰 사진가와 취미 사용자, 오래된 백업과 외장 드라이브를 정리하는 사람, 공유 폴더를 정리하는 소규모 사무실과 IT 관리자, 위험 없이 공간을 되찾고 싶은 NAS 사용자예요.

**모델:** 무료 CLI(신뢰와 입소문을 쌓아요) + 유료 **Dupehunt Pro** 데스크톱 앱을 한 번 구매하는 라이선스로 판매해요(예: Gumroad, itch.io, Microsoft Store). CLI는 GitHub Sponsors 후원도 선택적으로 받을 수 있어요.

**제안 가격:** Pro 개인용 한 번 구매 19–29달러, 소규모 사업자 라이선스 49달러. 스토어와 결제 플랫폼 수수료는 곳마다 다르니 최종 가격을 정하기 전에 꼭 확인해야 해요.

**Pro 아이디어:**
1. GUI 검토 화면: 비슷한 이미지 HTML 보고서를 키보드 선택, "이걸 남기기" 버튼, 원클릭 격리/되돌리기가 있는 대화형 앱으로 만들어요.
2. 감시 폴더와 NAS 공유 폴더를 예약 스캔하고, 매주 "되찾을 수 있는 공간" 요약을 보내요.
3. 추가 비교 기능: 비슷한 동영상(프레임 해시), RAW + JPEG 쌍 탐지, EXIF를 고려한 남기기 규칙(가장 높은 해상도 / 카메라 원본 남기기).

**출시 전에 할 일(직접 하실 단계):**
- [ ] 비공개 저장소에 푸시하고 v0.1.0 태그를 달아요.
- [ ] Windows, macOS(Intel + Apple Silicon), Linux용 릴리스 바이너리를 빌드하고, 판매할 계획이면 Windows/macOS 빌드에 서명해요.
- [ ] 실제 사진 라이브러리와 Windows(NTFS 하드 링크, 긴 경로)에서 테스트해요.
- [ ] 무료와 Pro의 경계를 정하고 유료 앱용 짧은 EULA를 써요.
- [ ] Gumroad/itch.io/Microsoft Store 판매 페이지를 만들고, 현재 수수료와 세금 처리를 확인해요.
- [ ] 판매 페이지용 짧은 데모(스캔 → HTML 검토 → 격리 → 되돌리기)를 녹화해요.
- [ ] 지원용 이메일과 간단한 소개 페이지를 준비해요.
