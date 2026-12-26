# 기능 상세 계약 (ID는 추적표와 동일)
상태: 기능은 제품 전체 목표이며 이 문서는 구체적 동작 정의다. 지원 안 되는 API나 기기에서 이유와 폴백을 명시하고 PASS 처리하지 않는다. 영상 UI만 보였던 기능도 명세에 정의한다. 입력·오류·권한·완료 증거를 항상 포함한다.

## S — 시스템 제어
- S01 밝기: 현재 모니터, 실제 값 0~100, 변경 후 재조회. 지원 가능한 내장/외부 모니터, 디스플레이별 감지. Windows WMI/DDC/CI 후보·Mac 공개/검증 가능 수단 검증. 밝기 hardware 접근 불가 시 OS 설정 열기 표시(소프트웨어 감마를 실제 밝기라고 표기 금지). 0%로 실수하지 않게 최소치 설정.
- S02 볼륨/음소거: 현재 출력 장치/기기 별 level, 장치 변경 반영, mute 토글. Core Audio(Windows)·CoreAudio/macOS 후보, 지원하지 않는 장치는 표시. 연속 조작 rate-limit, ACK 값 반영.
- S03 Desktop 이전/다음: W09를 핸들; 키보드/원격 gesture; platform capability와 resulting state 제공. 모르는 상태는 추측하지 않는다.
- S04 Corner Dial: corner dwell/단축키/클릭 호출, brightness/volume/타이머 등의 설정 가능한 대상, 스텝·방향·숫자 라벨, 접근 키보드.
- S05 Edge Slider: 지정 엣지, 클릭/hover 정책, drag/scroll/키보드±, 밝기/볼륨 혹은 선택 모듈. 일시 중단 및 충돌 회피.

## L — 런처·집중
- L01 전체 설치 앱/즐겨찾기/최근 목록 검색·실행, OS가 제공하는 실제 앱 식별자를 사용, 앱 누락·실행 실패 표시. 브라우저 URL/file/shortcut도 명시적 등록. 원형 런처+전체 grid/list, 사용자가 순서 수정.
- L02 대시보드 위젯: 사용자 지정 그리드 크기/정렬/표시·숨김, date/clock/timezone, 배터리(센서 없으면 N/A), 실제 device status. module registry에서 widget type 추가·제거, 오프라인에서 로컬.
- L03 날씨: 수동 입력 도시/선택 위치 권한, 사용자가 선택한 provider. 마지막 조회/오프라인 캐시, API 없으면 연결 안내(외부 통신 opt-in).
- L04 걸음 수: iOS/Android 사용자가 승인한 보건 데이터 연동 시 걸음 집계만 접근, 데스크톱 센서 없으면 N/A. 원본 수집·의료 판단 금지. 모바일 거부도 다른 기능 유지.
- L05 오늘 일정: 로컬 일정/ICS 읽기·등록, 선택 OS 캘린더 adapter 또는 사용자 승인 연결. 시작/종료/시간대/다음 일정 표시, 없음·동기화 실패 명시.
- L06 습관: 사용자 정의 체크리스트, 일일/반복, 완료 수/전체, date boundary/시간대, 수정/삭제, local.
- L07 테마: 중립/모노크롬 LCD/앰버/청색/컬러 픽셀(독자 아이콘), dark/light/high contrast/텍스트 크기. 즉시 미리보기/저장/초기화.
- L08 방해 앱 마찰: 사용자 지정 앱, launch challenge 코드 입력 또는 취소; 핵심 launch paths/호스트 에이전트 수단에서 gating. 다른 앱의 직접 실행을 막는 범용 OS 정책이라고 주장 금지. OS 감지 기반의 opt-in reminder, 사용자가 언제든 pause/override. 응급·접근성 도구 제외.
- L09 사용 시간/긴 휴식: 활성 앱 change/idle duration 이벤트 기반 옵트인, per-app duration·일별 합계·가장 긴 무사용 간격. 기록 기간/제외/삭제. 잠금·절전·시계 변화 정확히 구분. 사용자가 권한 주지 않으면 없음.
- L10 알림 Pager: 자체 앱/사용자 승인 소스의 허용 알림만 요약, 이전/다음, 출처/시각/수량, DND를 존중 가능한 APIs만, call action은 제공 앱에 위임 및 사용자 직접 클릭. 전 시스템 알림을 몰래 접근하지 않는다; 플랫폼 미지원은 자체/연결 소스만.
- L11 선택 맥락 추천: 활성 앱/사용자 선택 텍스트/파일(허용된 경로)의 content-type에 맞는 commands, 예: PDF→비교/압축, 사진→WebP, 글→메모, 자동화. 원문 외부 전송 없이 로컬 규칙 기본; selection 불명확 시 수동 drop.

## A — Ambient 및 음악
- A01 연동: Spotify/Apple Music 및 OS 지원 media session의 사용 승인 메타데이터/재생 상태/재생·일시정지/다음·이전(실제 권한 범위). 사용자가 가진 음악 플레이어를 제어, 오디오 재생 엔진 대체하지 않음. 명시 OAuth scope, 유효하지 않으면 reconnect. OS, 서비스, 계정별 지원 차이 표시.
- A02 LP/독창적 시각화: 재생 시 회전/음소거/일시정지 반영, artwork 없을 때 자체 placeholder. 동일 track event dedupe, rendering visible only.
- A03 album art + 가사: 권한 있는 현재 cover/album stack/history(메타데이터만)와 provider가 허용한 lyrics present; 타임라인 제공 시 동기화, 아니면 해당 없음. 새로 가사/음원을 복제·추출해 제공하지 않는다.
- A04 Scene presets: Day Studio/Night Studio/Record Focus(임시 독자 명칭), 동적 이미지/조명/레이아웃. 프리셋 편집/미리보기. native desktop integration/정상 foreground가 사용될 때 뒤로 가거나 숨김.
- A05 Work area: 기존 배경 유지 toggle, 프레이밍(넓게/중간/가깝게), 선택 디스플레이. 배경 원복, 작업창 조작 방해 금지.
- A06 On desktop 토글/단축키, only while playing, 로그인 시 시작(기본 OFF); pause 상태에서 해당 설정이면 숨김.
- A07 lyrics style: 텍스트 카드/자막형, 접근성 일반 텍스트, 노출 옵션. 제공되지 않으면 "가사 정보 없음".
- A08 액자에 사용자가 로컬 사진 선택, 안전 파일 URI/썸네일 local, 제거/교체.
- A09 시즌/색조 테마 선택 또는 opt-in 날짜 자동 변환, 무한 refresh 금지. 다른 모듈과 독립적으로 비활성화.

## F — 드롭 파일 도구
- F01 바탕화면/플로팅/Slide Over/Dock drag-drop 대상. 파일·다중 파일·폴더(범위 확인 필요), path normalization, MIME+magic sniff, 크기/읽기 가능 검증, 동일 파일 중복 방지.
- F02 파일 타입에 따라 원형 메뉴 또는 접근성 list 동기 표현. Format/Compress/Upscale/Transcribe/Edit/More; 지원 범주, custom action 배열, 마지막 사용 옵션. 동작 전 예상 출력/장소/비용/원본 유지.
- F03 이미지 PNG/JPEG/WebP/HEIC(플랫폼 encoder 지원 검증)/PDF 변환, PDF→이미지, 문서 텍스트/PDF 변환(설치된 엔진으로 지원 범위), AV MP4/WebM/WAV/FLAC/MP3 등 사용자 제공 파일에 한해 변환; decoder/encoder 명확히. 지원 실패는 이유. 여러 파일 출력명 충돌 suffix, metadata 선택 보존/제거, transparent/color profile 설정.
- F04 압축: 이미지 품질/크기, PDF/영상 압축(실제 engine), 파일 ZIP archive; 압축 전/후 실제 바이트, 추정과 실제 구분, 압축 무의미할 때 안내.
- F05 업스케일: 2×/4× 일반 보간 기본, opt-in local model 선택 시 download/license/메모리. 원본/결과 비교, 해상도 검증, 과도한 향상 품질 약속 금지.
- F06 오디오/비디오 → text: 로컬 선택 전사 엔진 기본 가능(설치 선택), 한국어 포함 언어/타임스탬프, 입력 음성 접근 승인. 밖으로 전송할 경우 별도 확인. transcript 원본 생성·검증.
- F07 SRT/VTT/TXT export, 정렬/타임코드 overlap validation, 원본 소리 삽입 없음. 자막 수정 후 export.
- F08 기본 편집: 이미지 회전/크롭/리사이즈, 투명/메타데이터 옵션, PDF 페이지 분리/병합(권한 파일만), AV 구간 잘라내기(업로드/사용자 선택의 기존 소재), 텍스트 결과 편집. preview+Undo, non-destructive.
- F09 공통 job queue: queued/running/canceling/succeeded/failed/partial; progress 실제 엔진 이벤트 또는 indeterminate, 병렬 수 제한, 원자적 output, 열린 출력 폴더, 재시도/취소/로그. 원본/타깃 SHA 또는 크기/포맷 검증. 외부 툴 shell 문자열 생성 금지.

## M — 마이크로 유틸리티
- M01 타이머/스톱워치: 시작/일시정지/재개/리셋, Pomo 선택, 종료 알림·local sync, 잠금/sleep 복원, 시스템 시계 변경 테스트.
- M02 Notes: 빠른 텍스트·검색·날짜·프로젝트 연결, autosave atomic, 삭제/복구·내보내기.
- M03 계산기 및 단위변환: 산술/퍼센트/입력 오류/메모리, 길이·무게·시간·온도·데이터 크기(단위 정의 테스트). 환율은 별도 최신 데이터 승인 필요, 기본 없음.
- M04 D-day/날짜 countdown: 날짜·시간대·매년 반복·정렬·오늘 처리·추가/수정/삭제.
- M05 Checklist: 항목 추가/완료/순서/프로젝트 공유 선택, 오프라인.
- M06 체스: 독자 UI, 표준 규칙(체크/메이트/캐슬링/앙파상/프로모션/무승부), 로컬 2인/선택 경량 엔진(라이선스 검토), Undo/New Game; 사용자 설치 옵션.
- M07 솔리테어: 공개 일반 규칙(Klondike 등), 독자 UI·기록, shuffle seed, 유효 이동/Undo/New deal, 승리.
- M08 휴식 미니게임: **독자 아케이드 슈팅**, 기존 영상/특정 게임 레벨·적·시각·음향 복제 금지. 키 입력/점수/종료/일시정지, 5분 제한 옵션; 모듈 off 기본, 실행 중에만 렌더.

## R — 스마트폰 및 태블릿 Controller
- R01 QR/짧은 확인 코드로 사용자가 승인한 동일 LAN 기기 페어링, device name/fingerprint/permissions, 보안 연결 및 token revocation.
- R02 대상 host/online/latency/battery(지원 시), 여러 호스트 선택, reconnect/backoff, disconnect; host 잠금 시 제한.
- R03 밝기/볼륨/mute/desktop left-right/창 스냅 등 허용 command를 gesture/slider/button으로 전송. actual ACK/readback, idempotency/rate limits, hardware unsupported 안내.
- R04 host installed 앱 즐겨찾기/launch, 프로젝트 복원은 권한 내, 결과 표시. arbitrary shell/cmd/path 전송 금지.
- R05 위젯 편집, timer/일정/음악/status 선택, host agent status + 승인 필요 알림만, 각 사용자 opt-in.
- R06 로컬 상태/타이머 양방향 즉시 업데이트, Spotify 등 승인 미디어 소스 제어/메타데이터, supported provider만. 공개 WAN 기본 없음. companion UI는 iOS/Android browser + 안전한 로컬 연결 또는 thin app; 실제 동등성 시험 후 선택. 서버 미인증 HTTP 금지.
- R07 remote security: sessions scope(launch/control/media/status), 명시 수신기 toggle, 정지/해제 all, command audit sans sensitive bodies, failed login rate limit, no discovery broadcast sensitive info.

## G — AI 에이전트 상태 및 선택 AI
- G01 Claude Code 통합: 공식 지원 hook/events/사용자 설치 가능한 emitter를 우선 검증, process start/working/waiting approval/completed/error/last update와 사용자 허용된 task summary. 실제 사건으로만 갱신, heartbeat/stale after threshold. 추측·스크린 scraping 금지. Claude Code 및 이후 선택 Codex/기타 adapter.
- G02 AI 처리: none/local/authorized external provider 선택, plugin capability prompt/cost/redacted preview/consent. API key OS credential vault; 앱 자체 AI 채팅이 중심 아님. 파일 추천/요약/분류는 local rules로도 작동.
- G03 승인 대기 notification, 앱에서 해당 terminal/project 열기, 실제 agent approval을 대리 누르지 않음(명시 consent+공식 연동 없는 자동 승인은 금지). stop monitoring toggle.

## C — Context 프로젝트 맥락
- C01 project create/edit/archive/delete, tag/color/notes, files/folders/links/app references, default workspace. 참조만 저장; 원본 자동 이동 금지.
- C02 snapshot: opt-in foreground & selected apps/windows geometry and display mapping, browser open tabs는 지원 브라우저 extension/explicit export만. 파일 문서 참조는 접근 허용 시만. 선택 저장/자동 저장 주기 최소.
- C03 restore: resolve per-OS app ID/path remap, directory bookmarks, URLs, open declared files, W10 positioning/monitor fallback. preview missing/nonexistent apps, skip/replace selected. 기존 미저장 앱 강제 종료 금지. 로그 및 undo window placement.
- C04 맥락 제안: 반복 조합 로컬 이벤트 기반, 사용자 제안 accept/reject, 자동 전환은 별도 opt-in; 오탐 발생하면 revert, 중지.
- C05 Mac↔Win 프로젝트 메타데이터 export/import/선택 pair sync; path alias + app alias mapping, binary transfer 사용자 직접 선택, timestamp/revision conflict. 별도 동기화 API/서비스 강제 없음.

## FL — Flow 파일 자동화
- FL01 사용자가 선택한 folder watch, debounce/ignore temporary/download incomplete, FSEvents/read-directory changes/watch crate 검증, 권한 취소.
- FL02 rules editor: extension/MIME/date/name/size/approved OCR text 등 조건→safe rename/copy/move/archive/convert/tag, dry-run 계획, collisions, batch undo.
- FL03 SHA-256 exact duplicate 후보, 유사 이미지는 optional perceptual hash; 자동 영구 삭제 금지. 사용자가 확인 후 휴지통.
- FL04 파일 내용/제목 기반 파일명 제안, 한글·날짜 패턴/Windows invalid chars 검증, preview, undo.
- FL05 배치 승인/예약, run ledger per file, partial failure/retry/cancel, reentrancy guard, no recursive watcher loop, user explicit opt-in.
- FL06 watched folder/index pass-through: scope 제한, 유휴 backoff, sleep resume coalesced scan.

## RC — Recall 작업 기억
- RC01 clipboard text/file references opt-in, 실제 change event / 저빈도 fallback (OS 제약), secrets/password/secure app/type exclusions, clear/delete/retention; 클립보드 원문을 로그/외부로 전송 금지.
- RC02 최근 파일·웹 링크·선택한 스크린샷/문서 history; 자동 화면 연속 캡처 금지. 캡처는 명시 단축키/허용 범위, OS 권한, 미리보기.
- RC03 local index SQLite FTS5 + 한글 검색 전략 검증, file metadata/text from allowlist, scored results/source link, optional on-demand local embedding. 미지원 포맷 이유.
- RC04 검색/필터(날짜/프로젝트/type), snippet+open location, export/delete/clear/rebuild, offline. history off 시 즉시 수집 중단·삭제 선택.
- RC05 민감 예외/수집 일시 중지, retention/size quota, storage migration/삭제 전 preview.

## AT — Atlas 창작 자료
- AT01 프로젝트 asset ref(사진/영상/오디오/PDF/글/URL + 사용자 승인 폴더), import copy vs link 명시, 원본 위치/누락 재연결.
- AT02 thumbnail/metadata/duration/dimensions/WAV waveform(사용자 파일 분석), lazy cache; 실제 재생/미리보기 또는 기존 앱 열기. 음원 재구성/생성 금지.
- AT03 tag/collection/rating/notes/검색, 프로젝트와 다중 연결, 중복 ref dedupe.
- AT04 가벼운 gallery/list + contact sheet/export selected manifest, 사진/영상/음원 assets; batch rename/convert는 Flow·F 재사용.
- AT05 cache caps/cleanup, 파일 변경 감지/relink/경로 remap, 사용자 삭제 시 원본 유지 기본.

## O — Operator 시스템 자동화
- O01 workflow 구성(트리거 manual/hotkey/schedule/folder/event → 조건 → action → 결과), 데이터 타입 표시, small graph/list, save/load schema version.
- O02 node catalog: launch/OS shortcut, file safe operations/convert, window snap/restore, timer/note, approved HTTP/AI optional; 각 명령 registry와 범위 검증. 임의 쉘은 O03.
- O03 스크립트/플러그인: 사용자 직접 선택/읽기, manifest permissions, isolation worker, env sanitized, no shell concatenation; 신뢰되지 않은 코드는 실행 전 경고, 관리자 자동 상승 금지, timeout/revoke.
- O04 반복 패턴 제안: 이벤트 카운트 local, 사용자 동의 전 자동 실행 금지; dry-run/diff, destructive/external approval; 로그/취소/재시도.
- O05 workflow run safety: scoped IO, preview/dry run, plan/run separate, transaction/undo compensations where possible, partial results. 무한 루프·재귀 watcher 방지.
- O06 로컬/외부 AI node 선택: G02 동작, 토큰/비용 제한, redaction, prompt injection을 파일 데이터로 취급. 정책 우회/비밀 접근 금지.

## B — Bureau 행정문서 도구
- B01 HWP/HWPX/PDF/DOCX/XLSX/CSV batch import, detect and capability. HWP binary는 라이선스 허용 설치된 엔진/공식 가능한 변환 경로, HWPX zip/XML 안전 parser; 실제 지원 불가 시 이유, 원본 유지. 문서 비밀번호/DRM 우회 금지.
- B02 text/table extraction & export utf8/CSV/XLSX, 입력 파일별 line/page/source cell provenance, Korean encoding·병합 셀·빈 값·수식/원본 데이터 구분, 기계 판독 불가 PDF OCR 선택.
- B03 문서 비교: text diff + 페이지/표 요약, 사용자 선택 정규화, structured changes 원문 위치 표시, 서로 다른 파일 유형 지원 범위. 결과 review, 원본 변경 X.
- B04 개인정보 마스킹: 휴대전화/주민번호 형태 등 로컬 pattern 후보, 검토 후 export. PDF는 실제 redaction(텍스트/metadata/embedded content 검증) 또는 안전 rasterized sanitized output(선택)로 이전 글자 복원 불가 확인. 엑셀 숨은 시트·주석·메타데이터/수식 확인. 단순 도형 overlay로 완료 금지.
- B05 명단/평가 취합: 여러 문서의 표·대상자/총평/항목별 의견을 스키마에 매핑, 누락/중복/불일치 보고, 수량 reconciliation, XLSX 결과 + source mapping, 사용자가 최종 확인(예: HWP 73개 평가 자료).
- B06 증빙자료 정리: 승인된 폴더에서 파일명/날짜/사업명 기준 후보, 체크리스트/manifest/ZIP, 원본 보존, 누락·중복 report.
- B07 보고서 초안: 사용자 선택한 추출 데이터로 Markdown/DOCX/XLSX 요약 템플릿, 출처 추적/원문과 비교, AI 선택 사용(외부 전송 요청·승인 후만); 수치 확인 및 필수 필드 누락 강조.
- B08 문서 batch queues: F09 재사용, source read-only, encoding/locale, 실패 파일 개별 재시도, 작업별 임시 파일 정리.
