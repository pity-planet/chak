# QA 및 품질 게이트
기능 추적표에 나오는 각 ID는 양 OS별 상태와 근거를 기록. 플랫폼 특정 요구 K01 등은 명시 N/A; 모바일 R/L04는 host 양쪽 및 iOS/Android 별도 상태. UI mock/VM/lint 빌드는 실기기 PASS가 아니다. 실제 기능 불가 시 UNSUPPORTED/부분 지원 상태, 폴백 증거 및 결정 요청. 
## 단계별 공통 게이트
- 테스트 입력은 synthetic fixtures/임시 폴더. 사용자의 실제 파일/실제 개인 계정으로 자동 실행 금지. 적법한 승인 계정만 연결.
- 구현 코드 리뷰, unit/integration test 실제 성공, native OS 실기기 행동 검증, 캡처된 evidence. 깨진 테스트를 skip으로 회피하지 않는다.
- 접근성: Tab, Shift+Tab, Enter, arrows, Esc, focus ring, readable label, reduced-motion/contrast, Korean input/IME. 화면 밖/클리핑/zoom 125%/150%/200%, 1024×768, 4k, dual-monitor mixed scaling, 폰 가로/세로.
- 상태: permission missing/revoked, offline, duplicate, malformed file, stale focus, sleep/resume, monitor disconnect, app kill/restart, partial, cancel, concurrent input, lock, unsupported.
- 사용자 데이터 무손실: 원본 bytes/hash 불변 기본, 휴지통에서 재생성 fixture 복구, 중단 시 temp cleanup. 전송/캐시/로그에 민감 노출 없음.
- stage 또는 OS별 fail일 때 stage report에 상세 재현 절차. 해당 증거 없는 ID는 PASS 금지.

## End-to-end 실기기 13 시나리오
1. macOS·Windows 설치→tray→global hotkey→Slide Over, 클릭 패시브/typing focus, 좌/우와 pin, detach/reattach, ESC focus restore, 2개 모니터 분리/다중 DPI. 30 사이클, native screenshots/trace.
2. 다른 실제 앱 3개 snap 좌/우/quarter/restore, 가상 데스크톱/Spaces native behavior, hidden Dock/launcher에서 설치 앱 실행, 두 개 실제 제3자 앱 창을 Slide Over 슬롯에 등록→호출→접기→원래 위치 복구(W12), failure/permission denial.
3. macOS test dir에서 Finder 1/다중 선택 후 plain Backspace→휴지통→복구. 텍스트·검색·rename·IME·빈 선택·다른 앱·Trash·secure mode·permission revoke·외부 드라이브 부정 테스트. Windows Explorer option ON/OFF 각각 검증.
4. display/volume controls slider, hardware readback, brightness unavailable fallback, lock/unsupported. corner dial UI state/keyboard and reduced motion.
5. Drop Ring PNG→WebP/JPEG/PDF, text/PDF 지원 범위, compress before-after bytes, upscale actual resolution, sample AV transcribe→SRT/VTT/TXT, edit one asset; queued cancel/partial error/malformed/duplicate paths, source hash.
6. 승인된 음악 계정 또는 OS test player로 재생/일시정지/트랙 변경, 메타데이터/artwork/lyrics availability, 독자 ambient scenes, display toggle, photo frame, original wallpaper restore. 권한·API 실패 시 명시. 영상/음악 원본 자산을 테스트 결과물에 복제하지 않음(독자 placeholder).
7. Mac/Win 각각 iOS/ Android 승인 LAN pair, brightness actual/volume, virtual desktop/launch, timer status/Widgets real updates, stale/offline/revoke/invalid cert/replay. 다른 기기 명령 거부. 공개 네트워크 미노출.
8. Claude Code official approved event로 agent running/approval/completed/error/stale 상태 표시; 실제 작업 task summary consent, remote widget. AI off 시 기본 기능 계속.
9. Lecture: date/weather/steps(if available)/calendar/checklist/notes/calculator/converter/dday, challenges app launch, pause/override, pager own alerts, use interval. 독창적 chess/solitaire/arcade 단위 테스트 및 실제 UI 조작.
10. project A/B with 2 apps/3 files/URLs, windows placement save/restore Mac/Win, missing files/OS-mapped app alias, metadata import/export conflict. force-close하지 않음.
11. watched temp folder dry-run→execute rename/copy/convert, duplicates list, undo, watch recursion, malformed/partial retries. Recall opt-in capture/search/delete/clear/retention, secret excluded. Atlas photos/videos/docs/audio link/cache/thumbnail/tag/export/relink.
12. Operator workflow manual→condition→window/file utilities; denied script, timeout, dry-run exactly matching actual plan; opt-in AI redaction/external consent. Bureau sample HWP/HWPX/PDF/XLSX batch extraction/compare, 실제 마스킹 복원불가 검증, 평가 의견 누락 보고, 증빙 ZIP 및 보고서 산출.
13. macOS와 Windows clean install/relaunch/uninstall, modules disabled idle perf, visibility RAF 0, background jobs bounded; remote revoke, pause global, data export/delete, stage 16 실제 60~90초 무음 쇼케이스.

## 수치·근거
각 ID 기록: accepted input, actual result, OS/build/machine, reproducible test path, exact status, evidence path. P02 예산 docs/06의 실측 표 기준. 성능 미달은 예산 이슈로 추적. 보안·데이터·접근성 fail은 release blocker.
## Release checklist
- [ ] 모든 요구 ID 구현 위치/증거, 미지원 사유/폴백
- [ ] 공통 UI/실제 어댑터 분리, no mock shipped
- [ ] Mac / Windows / mobile actual tests 표시
- [ ] native permission and opt-in disclosure
- [ ] Backspace 부정 테스트/휴지통 복구
- [ ] remote auth/revocation/cert/payload test
- [ ] source files hash/masking tests/undo
- [ ] reduced motion/keyboard/ko-IME/monitor
- [ ] measurements, installer & checksum, license
- [ ] feature walkthrough video from actual build (not example mock)
