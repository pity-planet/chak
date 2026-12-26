# Stage 05 — 플로팅 Drop Ring·파일 처리 엔진
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 04
- 필수 추적 ID: F01 F02 F03 F04 F05 F06 F07 F08 F09
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- 파일 드롭/ring/list 메뉴 typed context, MIME magic/size/multiple, approved paths, preview action/options/target, collision policies.
- bounded cancellable job queue, input hash/read-only, temp validate atomic finish, real progress and partial errors. unit fixtures, malformed archive/codec safety.
- 이미지 (PNG/JPEG/WebP, HEIC capability, PDF), PDF/image, 지원 가능한 문서 및 AV 변환 adapters; 실제 decoder/encoder, optional FFmpeg/approved engines license/version. 압축 실제 bytes, 2x/4x upscale actual resolution, local optional model.
- 사용자가 선택한 음성/영상 local optional transcriber, Korean timestamps, export SRT/VTT/TXT; 기본 edit image crop/rotate/resize/PDF pages/authorized AV trim, preview outputs.
- test output metadata, MIME/extension/hash, source unchanged, cancel mid job, denied paths & duplicate, disk full, missing engine, no UI stalls.

## 산출물
각 real tool adapter, queue UI, test outputs and checksums, install optional engine instructions.
## 종료 게이트
F01~09 각 실제 출력/검증/미지원 사유; audio transcribe may require explicit optional engine install & fixture, mock success no.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 05 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
