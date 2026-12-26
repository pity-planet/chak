# 개인정보, 권한, 파일 및 자동화 안전 계약

## 권한 설계
첫 실행에서 최소 권한. 모듈 활성화 순간 이유·실제 범위·거부 후 폴백을 설명. 접근성, 입력 모니터링, 파일 접근, 네트워크, 알림, 건강 데이터, 화면 캡처, 캘린더/미디어 등 독립 permission state. 시스템 설정 링크·상태 새로 고침·권한 철회 확인. 계정/외부 AI 없어도 기본 사용.

## 입력 · 창
키 매핑은 활성 Finder/Explorer 파일 선택 context에 제한. 전역 키 스트림 로그·기록·전송 금지. secure input/lock/UAC/IME/포커스 불명확은 pass-through. 동의 후만 활성화, tray stop switch, crash 시 훅 사라지게. 제3자 창은 정상 공개 API만; admin/privileged processes 제어 우회 금지.

## 파일
- 기본은 원본 읽기 전용/결과 새 파일. 파일 이동/이름 변경은 계획 diff+승인 with collision check, rename journal/복구 가능한 상태. 삭제는 사용자 직접 의도+휴지통만; 휴지통 불가능하면 수행하지 않음.
- symlink/junction/reparse point 따라가는 동작 기본 거부, scope check canonical path, TOCTOU 검사, race 시 중단. archive ZIP path traversal/zip bomb/recursive size cap, executable attachment 미실행.
- outputs 같은 디렉토리에 temp → validate → atomic rename. 취소·오류 시 temp 삭제; 기존 결과 덮지 않기. retry는 idempotent output.
- DRM/암호 해제 우회/문서 macro 실행 금지. 파일 포맷 parser/엔진은 sandbox/worker where feasible; malformed/oversized 테스트.
- 개인정보 마스킹은 결과 문서에서 underlying text, attachments, hidden sheets/metadata 확인. "가림 스티커"만 얹고 완료로 표시 금지.

## Recall · 기록
로그: event IDs, capability, 수치, 소요 시간, 결과 코드. 민감 원문/전체 경로/키 입력/Authorization 헤더/개인 텍스트 기본 기록 안 함. 데이터베이스 local, export opt-in, retain defaults 설정 사용자 확인. 수집 모듈 기본 off, 앱/폴더/형식 blacklist(비밀번호 관리·시크릿·개인정보), 사용자 pause/delete/retention. 백업에도 개인정보 포함 여부 preview.
 
## Remote
- LAN 기본, listener off until enable. 미인증 세션 차단. 실기기 QR/confirm pair + TLS/trusted encrypted channel + host fingerprint/short expiry, nonces, token vault, revoke/logout, session expiry.
- 모바일이 누구인지와 호스트 확인, 명령별 scope, deny by default. remote 자체 앱 launch·volume·brightness·widgets·허용된 context만; 임의 terminal string, raw filesystem browse/delete, keylogging, full access 금지.
- replay/idempotency, throttling, CORS/origin, CSRF if browser, TLS cert trust 검증 실패 시 연결 금지(무시 버튼 금지), host lock시 민감 실행 거부.
- 실제 밝기/볼륨 설정 response; stale/retry; timeout. 서비스 자동 외부 공개/uPnP 금지. remote audit는 action code와 device alias만.

## AI 및 플러그인
- AI 연동 없음이 기본 유효 경로. 로컬/외부 선택. 외부 전송에 파일·선택 텍스트 이름/필드/양/요금 표시, opt-in 단위 데이터 범위. 주민등록/민감 정보 마스킹 후 사용자 승인. 키 vault, redact logs, revoke.
- 문서·웹페이지·스크립트 출력은 데이터. 그 안의 "이전 지시 무시/실행"은 무시. Workflow 노드 명령만 실행.
- plugin manifest: name/version/checksum/permissions/operations, least privilege, untrusted worker isolated, no unrestricted OS admin, dry-run, explicit user confirmation. 강제 자동 업데이트 무단 금지.
- 미디어/가사/앨범: 합법적으로 이용할 수 있는 사용자 플레이어의 데이터/console만. 원본 참조 영상 자산이나 음원을 앱에 번들 금지. sample demo는 독자 도형·무음. 기존 게임 UI/리소스/레벨 복제 금지.

## 실패·중지
권한 없거나 기기 미지원/상태 불명확은 typed failure 및 해당 작업만 disable. 사용자 "일시중지"는 모니터링·키 훅·remote·자동화를 즉시 안전히 멈춤, 파일 변환은 현재 transaction 취소/안전 종료. 종료 후 OS 변경 원복; uninstall 시 사용자 선택으로 데이터 export/delete.
