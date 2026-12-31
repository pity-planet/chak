# macOS 0.6.7 점검 · 2027-01-01

## 수정

- `window_commands.rs`, `slide.rs`, `share.rs`, `ambient_commands.rs`에서 설정 인자와 Windows 전용 배치·알림 분기를 바로잡았습니다. Mac 패널은 저장한 너비를 유지하고 열 때만 쪽별 최소 너비를 적용합니다.
- `commands.rs`에서 설정 열기 단축키의 호출을 허용했습니다. `Slide.svelte`, `App.svelte`, `settings/index.ts`에서 Mac의 아이폰 조회와 Windows 설정 진입을 막았습니다. `Share.svelte`와 `net.rs`에 클립보드 범위와 1MB 제한을 표시합니다.
- `shot.rs`, `Shot.svelte`, `App.svelte`에서 스크린샷 자동 저장(기본 켜짐), 완료, Finder에서 보기와 휴지통 이동을 연결했습니다. 편집·삭제 전 저장본이 바뀌었는지 확인합니다.
- `bar.rs`, `shelf/tiles.ts`에서 분리한 타일을 다시 합쳐 넣지 못하게 했습니다. `pix.rs`의 게임 그림을 지우고 `finder.rs` 시험은 실제 임시 경로에서 같은 검사를 하도록 고쳤습니다.

## 검사

`git diff f00bb46 HEAD`와 MAC.md를 대조했습니다. 트랙패드·패널·음량 표시, 음악·날짜 갱신, 메모·집중 기록 이전, 창별 권한, 원격 QR과 수신 소켓의 시간 제한을 코드로 확인했습니다. 기존 Mac 사용자에게 첫 안내는 자동으로 뜨지 않습니다.

- Cargo는 오프라인·잠금 상태에서 최대 6개 작업으로 실행했습니다. `cargo fmt --all --check`, `cargo check -p operating-layer --features selftest --all-targets` 통과.
- `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`는 각각 실패했습니다. 수정 제외 대상인 `ol-platform-windows`에서 `raise_window`와 `snap`에 Windows 조건이 빠져 오류 117개, `ol-near` 미사용 경고가 납니다. 두 명령 모두 `--exclude ol-platform-windows`를 넣으면 경고 없이 통과합니다.
- `cargo test -q --workspace --exclude ol-platform-windows --no-fail-fast`에서 563개 통과, 31개 실패, 기존 무시 2개입니다. 개인 데이터·실제 장치·폴더 밖 접근을 피하려고 14개를 실행 대상에서 제외했습니다. core·storage·timer·focus·spend 별도 시험은 94개 통과, 1개 무시입니다.
- `npm run build`, `npm run build:remote`, `vitest run --root apps/desktop-ui` 280개 통과. `svelte-check --workspace apps/desktop-ui --threshold warning` 337개 파일 오류·경고 0개.

<details>
<summary>실패한 시험 31개 · 루프백 29개, sandbox-exec 1개, FLAC 1개</summary>

- **ol-drop** `another_upload_after_refusal_and_disconnect`, `files_go_over_whole_when_they_are_welcome_and_not_at_all_otherwise`, `nothing_comes_without_being_asked_for`
- **ol-operator** `a_script_works_in_its_folder_and_nowhere_else`
- **ol-platform-macos** `flac_reopens`
- **ol-remote** `a_flood_is_slowed_down`, `a_phone_that_is_just_saying_hello_is_switched_off_as_well`, `a_recorded_conversation_cannot_be_played_again`, `a_yes_after_switching_off_pairs_nobody`, `an_impostor_computer_is_noticed`, `codes_work_once_and_only_when_right`, `guessing_locks_out_and_noise_does_no_harm`, `nothing_answers_once_it_is_switched_off_whoever_still_holds_on_to_it`, `pair_then_use`, `strangers_and_removed_phones_get_silence`, `switched_off_means_closed`, `the_user_has_the_last_word`
- **ol-share** `a_connection_in_which_nothing_is_said_stays`, `a_removed_one_is_a_stranger`, `broken_stream_releases_receiver`, `comes_back_by_itself_and_stops_for_good`, `comes_for_files_when_the_way_is_closed`, `copied_files_come_to_the_clipboard_and_not_to_the_folder`, `hands_reach_only_who_allows_them_and_let_go_at_the_end`, `meets_copies_and_sends`, `no_one_is_met_unasked_and_a_no_counts`, `permission_revocation_releases_idle_input`, `remote_shutdown_breaks_idle_control`, `silent_controller_releases_keys`
- **operating-layer** `a_page_sends_only_what_the_person_has_before_them`, `what_was_put_away_or_left_lying_or_meant_for_another_is_not_sent`

루프백 리스너와 sandbox-exec는 실행 환경에서 차단됐습니다. AudioToolbox가 FLAC 인코더를 보고하지 않았고 임시 WAV 변환도 오류 1718449215로 거부했습니다. FLAC 지원 검사는 유지했습니다.
</details>

## 남은 확인

앱을 실행하지 않았습니다. 실제 권한과 단축키, Finder 저장 위치와 휴지통, 작은 화면의 Dock·패널 배치와 자정 전환, 음악 조작, 알림 소리와 두 기기의 유휴 연결은 실기 확인이 필요합니다. 다른 컴퓨터 조작, 파일 클립보드, 1MB 초과 달력, AI 한도 직접 조회는 이번 범위에서 제외했습니다.
