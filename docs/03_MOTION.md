# 애니메이션 철학 및 모션 구현
모션은 정보의 이동, 입력 피드백, 공간 관계를 이해시키기 위한 기능이다. 사용자의 사진에서 카드 스택, 원형 눈금, 그라데이션 물성, 숫자 변화, 오브젝트 간 연속성을 참고한다. 계속 움직이는 앱이 좋은 앱이라는 전제 금지.

## 모션 규칙
- 입력 1프레임 이내 시각 반응 목표, OS 작업은 pending 구분. 결과 확정 전 성공 표시 금지.
- 1개 gesture → 1개 주요 이동. 갑작스러운 대규모 스케일·과한 블러·과도한 bounce 금지.
- 표면/창이 움직일 때 위치와 포커스의 근거 유지. 닫을 때 호출된 원점으로 돌아가고 포커스도 반환.
- 일반 모션은 60fps 목표(30fps 이하 지속 시 정적/경량 모드), 사용자 reduced motion 및 Windows/macOS 시스템 설정 존중.
- JS animation loop는 visible + active gesture 조건에만. transform/opacity 우선. 렌더 안정성 검증; backdrop blur는 단순 고정 표면 우선, 저전력에서는 끔.
- 사운드 없음 기본. 햅틱은 모바일 opt-in, 다이얼 눈금마다 과도 발생하지 않도록 rate limiting.

## 토큰 제안 (ms/곡선)
| 토큰 | 시간 | 사용 |
|---|---:|---|
| press | 70~100 | focus/hover/press, scale .98 또는 밝기 |
| menu | 140~180 | context menu, 퀵 런처 |
| card | 180~240 | 카드 선택, hover stack |
| panelIn | 240~300 | Slide Over 열기; cubic-bezier(.2,.78,.2,1) |
| panelOut | 160~220 | 숨기기; cubic-bezier(.4,0,1,1) |
| layout | 220~320 | 위젯 재배치, 카드 → 상세 |
| gradient | 300~450 | 선택 accent 전환(한 번만) |
| result | 120~180 | 진행률/ACK/성공·오류 상태 |
| reduced | 0~100 | 오버슈트/회전/패럴랙스/플래시 없음, opacity 선택 |
숫자 애니메이션은 실제 old/new 값을 100~160ms 범위; timer는 1초마다 실제 잔여값 갱신(프레임 루프 금지). LP 회전은 재생 및 표면 visible에서만 저비용 transform, pause/hidden 즉시 정지. 모니터 리프레시 주기와 무관한 delta time.

## 상태 기계
- SlideOver: Hidden → Opening → PassiveVisible/FocusedVisible → Pinned/Detached → Closing → Hidden.
  - open 중 toggle close: 현재 transform/opacity에서 reverse; 애니메이션 완료 시 window hide; 레이아웃 state만 유지.
  - pin 중 닫기: 사용자의 명시적 닫기로만. background 클릭은 unpinned일 때 닫힘.
- Radial: Idle → DragHover → Expanded → ActionSelected → Preview → Queueing → Result/Failed → Idle. Drag cancel/esc 안전 복귀.
- Dial: Idle → Hover → Captured → Drag → CommitPending → Confirmed/Denied. OS adapter ACK가 실제 값. 입력 중 30~60Hz UI 보여주되 호스트 set 호출 throttle(최대 10~20Hz), 마지막 set 반드시 전달; offline/unsupported 회복.
- Card: collapsed/peek/focus/expanded/editing/reordered/hidden. FLIP 또는 동등한 geometry-based, 원 위치 기억.
- Remote: unpaired/connecting/connected/reconnecting/offline; 버튼 pending/acked/failed. 요청 ID 상관, timeout·복구.
- Audio: unavailable/paused/playing/metadataChanged; 앨범 change crossfade <=300ms, 플레이 중일 때만 animation.
- File: idle/drag-hover/options/queued/running/cancelling/completed/failed/partial; 결과 검증 후 상태 확정.
- Focus: running/paused/complete; 절대 종료 시각과 monotonic elapsed 혼용으로 시스템 절전 후 보정.

## 검증
120/60/30Hz, HiDPI/125% scaling, 화면 회전/멀티 모니터, 동시 toggle, Esc while animation, 화면 숨김 시 frame callback 0, 장시간 20분 재생, 타이머 sleep/resume, reduced-motion에서 입력 동일, 저전력 모드에서 blur off, 메모리 증가 없음. Stage 02에서 실제 창 모션, 04에서 링, 06에서 음악, 07에서 모바일 응답을 녹화 증거 남긴다.
