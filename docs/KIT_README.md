# Personal Operating Layer — macOS × Windows
## Claude Code 구축 키트 v1.0 · 2026-12-24

**이 패키지는 실행 가능한 완성 앱이 아니라 구현 계약과 참고 자료, 단계별 프롬프트 묶음입니다.** 제품명은 아직 확정하지 않는다. 내부 코드명은 `operating-layer`이며 사용자에게 노출할 브랜드, 색상 및 명칭은 구현 중 승인 범위에서 결정한다.

### 시작 방법
1. 이 ZIP을 **새 빈 개발 폴더**에 풀고, 그 안의 `CROSSPLATFORM_Operating_Layer_Kit`를 작업 폴더로 열어 Claude Code를 실행한다. 기존 프로젝트가 있다면 백업/브랜치에서 진행한다.
2. Claude Code에 아래 시작 지시를 넣는다. 루트 `CLAUDE.md`는 모든 단계에 적용된다.
3. `stages/00_PREFLIGHT.md`부터 순서대로 진행. **한 단계가 실제 테스트를 통과한 뒤에만 다음 단계**로 이동. Mac만 있어도 Windows 코드를 추측해서 완료 처리하지 말고 Windows CI와 실제 장치 테스트를 별도 기록한다.
4. `qa/FEATURE_TRACEABILITY.csv`의 ID가 하나라도 사라지지 않게 구현 근거를 연결하고, `qa/ACCEPTANCE.md`에 맞춰 실제 조작 영상·로그·테스트 결과를 남긴다.

### 첫 번째 메시지 — 그대로 복사
```text
루트 CLAUDE.md, README.md 및 docs/00_SOURCE_ANALYSIS.md부터 docs/08_RELEASE.md,
contracts/COMMAND_CONTRACT.md, qa/FEATURE_TRACEABILITY.csv, qa/ACCEPTANCE.md를 먼저 읽어라.
references/images 6개와 references/videos 4개 영상은 기능 및 디자인 원칙의 기준이며,
example의 데모 영상/스토리보드는 새로운 화면의 동작 의도만 보여 준다.
stages/00_PREFLIGHT.md만 먼저 실행한다. 저장소 구조, 실제 환경, OS별 기능 가능성,
권한, 기술 선택과 기능 ID 전수 매핑 계획을 보고하라.
그 뒤 stages/01_FOUNDATION.md부터 한 단계씩 완료 조건에 따라 진행한다.
UI가 보이는 것만으로 기능을 완료했다고 하지 말고 mock/실기기 미검증을 명시한다.
의미 없는 기능 삭제, Electron으로 임의 변경, 모바일·웹 데모로 데스크톱 앱 대체,
사용자 확인 없이 개인정보 전송 또는 파일 삭제를 하지 마라.
```

### 다음 메시지 템플릿
```text
이제 stages/NN_파일명.md를 실행하라.
직전 단계 보고와 미해결 ID를 확인하고, 이번 단계의 모든 구현·테스트·실행 증거를 남겨라.
완료 조건을 통과하지 못하면 그 원인·대체 동작·다음 검증 방법을 명시하고 멈춰라.
필요한 경우에만 내 승인을 요청하라. 다음 단계로 임의 진입하지 마라.
```

### 문서 지도
| 위치 | 목적 |
|---|---|
| CLAUDE.md | 최상위 구현 지시, 금지사항, 단계 절차 |
| docs/00_SOURCE_ANALYSIS.md | 영상 4개/이미지 6개 근거 및 확인 수준 |
| docs/01_PRODUCT.md | 제품 철학·비전·사용 흐름·범위 |
| docs/02_UX_SYSTEM.md | 디자인 사진 기반 UX 원칙, 화면 설계, 토큰 |
| docs/03_MOTION.md | 애니메이션 원리, 수치, 상태 기계, 성능 |
| docs/04_WINDOW_AND_KEYS.md | Slide Over, 전체 창 기능, Finder Backspace |
| docs/05_FUNCTIONS.md | 영상 필수 기능과 추가 모듈의 상세 계약 |
| docs/06_ARCHITECTURE.md | 기술 스택·OS별 어댑터·저장소·성능 |
| docs/07_PRIVACY_AND_SAFETY.md | 권한·파일·원격·AI·자동화 안전 |
| docs/08_RELEASE.md | 플랫폼 테스트·패키징·출시 조건·공식 API 안내 |
| contracts/COMMAND_CONTRACT.md | 공통 타입·IPC·이벤트·서비스 계약 |
| stages/ | 각각 독립적인 Claude Code 단계별 실행 지시 |
| qa/ | 요구사항 전수 추적표 및 검증 문서 |
| references/ | 사용자 제공 이미지와 영상(중복 제거, 무음 경량 참조본) |
| example/ | 신규 제품 동작 예시 영상 및 장면별 스토리보드 |

### 범위·제한
영상의 휴대폰 앱 소개와 사용자 이미지의 헬스 컨셉은 구분한다. 사진은 UX 원리의 근거, 영상은 실제 기능의 근거다.
모바일 데스크톱 원격 조작은 필수이며 iOS/Android 자체 런처 대체는 요구하지 않는다.
가상 데스크톱, 다른 앱의 창 조작, 오디오·밝기, 알림 연동은 OS·하드웨어·권한별 한계가 있으므로 실제 지원 여부를 검증하고 기능 상태를 표시한다.
원본 영상은 사용자 작업용 레퍼런스이며 재배포용 제품 리소스가 아니다. 음악/가사는 임의 복제 또는 공급하지 않는다.
