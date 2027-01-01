/** Every page of the settings window and every setting on it, by name: for the list, the search, and for what a page shows
    while its function is off. */
import { filterBy } from "../lib/search";
import type { Pic } from "../look/Pix.svelte";

export type Act = (work: () => Promise<unknown>, done?: string) => Promise<void>;
export interface Page {
  id: string;
  name: string;
  pic: Pic;
  /** What it does, in one short line. */
  line: string;
  /** The function that has to be on for it. Several pages may need the same one. */
  module?: string;
  /** Has a switch of its own, so that of the function only shows while it is off. */
  own?: true;
  /** Nothing of it is on Windows. */
  mac?: true;
  /** Nothing of it is on the Mac. */
  windows?: true;
  /** Shortcuts that belong here, shown below everything else. */
  keys?: readonly string[];
  /** What people call it, for the search. */
  words: string;
}
/** What shows files here. */
export const FILES = typeof navigator !== "undefined" && navigator.userAgent.includes("Windows") ? "탐색기" : "Finder";
export const GROUPS = [
  ["", [
    { id: "overview", name: "오늘", pic: "today", line: "", words: "홈 대시보드 처음 일정 할 일 타이머 날씨 음악" },
    { id: "features", name: "기능", pic: "grid", line: "", words: "개요 전체 켜기 끄기 스위치 추천" },
    { id: "permissions", name: "권한", pic: "guard", line: "", words: "허용 손쉬운 사용 접근성 화면 기록 마이크 보안" },
  ]],
  ["화면", [
    { id: "dock", name: "Dock", pic: "dock", line: "화면 아래에 앱과 위젯을 둡니다", module: "window", own: true, words: "독 위젯 시계 아이콘 색 투명 숨기기" },
    { id: "menubar", name: "메뉴 막대", pic: "menubar", line: "메뉴 막대의 색과 아이콘을 정리합니다", module: "window", own: true, mac: true, words: "메뉴바 상단바 투명도 배경 아이콘 폴더 정리" },
    { id: "taskbar", name: "작업 표시줄", pic: "dock", line: "", windows: true, words: "태스크바 작업표시줄 왼쪽 위로 옮기기 위치 자동 숨기기 시작 단추" },
    { id: "panel", name: "옆 패널", pic: "half_right", line: "화면 옆에서 오늘, 창, 앱을 꺼냅니다", module: "window", keys: ["today_open", "toggle_slide", "toggle_dock", "now", "pin"], words: "사이드 패널 사이드바 슬라이드" },
    { id: "windows", name: "창과 Slide Over", pic: "windows", line: "앱을 옆에 띄우고 창 크기를 맞춥니다", module: "window", keys: ["over_toggle", "over_attach", "over_next", "release_all", "desktop_previous", "desktop_next"], words: "슬라이드 오버 창 배치 분할 스냅 반으로 가상 데스크톱 스페이스" },
    { id: "music", name: "음악", pic: "music", line: "듣고 있는 음악에 맞춰 바탕화면이 바뀝니다", module: "media", keys: ["ambient"], words: "배경화면 바탕화면 월페이퍼 앨범 노래 스포티파이 애플 뮤직 계절 사진" },
    { id: "songs", name: "음악 보관함", pic: "recall", line: "날짜마다 들은 음악과 즐겨찾기를 모아 둡니다", module: "media", words: "들은 음악 기록 재생 내역 히스토리 일기 아카이브 즐겨찾기 좋아요 달력" },
  ]],
  ["조작", [
    { id: "pad", name: "트랙패드", pic: "move", line: "트랙패드를 쓸어 앱을 열고 음량을 바꿉니다", module: "window", own: true, words: "제스처 손가락 쓸기 모서리 밀기 터치패드 알림 센터" },
    { id: "edges", name: "화면 가장자리", pic: "beside", line: "마우스를 화면 끝으로 밀면 열립니다", module: "window", own: true, words: "모서리 핫코너 마우스 끝 가장자리 슬라이더 모든 화면" },
    { id: "dial", name: "다이얼", pic: "volume", line: "음량, 밝기, 타이머를 돌려서 조절합니다", module: "system", keys: ["dial", "slider"], words: "음량 밝기 볼륨 소리 노브 슬라이더 최소 밝기 음소거" },
    { id: "ring", name: "링 메뉴", pic: "ring", line: "오른쪽 버튼을 길게 눌러 할 일을 고릅니다", module: "system", own: true, keys: ["ring_open", "help"], words: "원형 메뉴 바로 실행 둥근" },
    { id: "hotkeys", name: "단축키", pic: "calc", line: "", words: "키보드 핫키 키 조합 바로 가기 키" },
    { id: "keys", name: "Backspace로 삭제", pic: "left", line: `${FILES}에서 선택한 파일을 휴지통으로 옮깁니다`, module: "keys", words: "백스페이스 지우기 휴지통 딜리트 파일 삭제" },
  ]],
  ["연결", [
    { id: "share", name: "기기 함께 쓰기", pic: "air", line: "내 컴퓨터끼리 클립보드와 파일을 주고받습니다", module: "share", words: "에어드롭 airdrop 클립보드 공유 유니버설 복사 붙여넣기 파일 보내기 받기 맥 윈도우 동기화" },
    { id: "usage", name: "AI 사용량", pic: "usage", line: "Claude, Codex, Gemini를 얼마나 썼는지 봅니다", module: "agent", words: "클로드 코드 코덱스 gpt 제미나이 gemini antigravity 토큰 한도 요금 작업 알림 연결" },
    { id: "ai", name: "AI", pic: "agent", line: "문서를 요약할 AI를 고릅니다", words: "인공지능 클로드 로컬 모델 api 키" },
    { id: "iphone", name: "아이폰", pic: "phone", line: "", windows: true, keys: ["iphone"], words: "조작 원격 마우스 키보드 휴대폰 알림 전화 문자 메시지 블루투스 연결 배터리 카카오톡" },
    { id: "remote", name: "휴대폰", pic: "phone", line: "휴대폰으로 이 컴퓨터를 조절합니다", module: "remote", words: "리모컨 아이폰 안드로이드 원격 qr" },
  ]],
  ["도구", [
    { id: "today", name: "오늘 설정", pic: "schedule", line: "일정, 할 일, 메모, 타이머, 알람을 한곳에서 봅니다", module: "focus", words: "캘린더 달력 알람 할일 습관 메모 디데이 계산기 집중" },
    { id: "pomodoro", name: "뽀모도로", pic: "timer", line: "", module: "focus", keys: ["pomodoro"], words: "집중 쉬기 휴식 포모도로 뽀모도로 pomodoro" },
    { id: "search", name: "검색", pic: "search", line: "앱, 창, 파일을 찾아 바로 엽니다", module: "system", keys: ["palette"], words: "찾기 런처 스포트라이트 실행 에브리싱 파일 이름" },
    { id: "files", name: "파일 변환", pic: "drop", line: "사진, 영상, PDF를 다른 형식으로 바꿉니다", module: "file", keys: ["drop"], words: "이미지 압축 용량 줄이기 형식 합치기 자막 동영상" },
    { id: "shot", name: "스크린샷", pic: "crop", line: "화면을 찍어 표시를 넣고 바로 붙여 넣습니다", module: "shot", keys: ["shot", "shot_screen"], words: "캡처 화면 찍기 캡쳐" },
    { id: "recall", name: "복사 기록", pic: "recall", line: "전에 복사한 내용을 다시 찾습니다", module: "recall", words: "클립보드 붙여넣기 히스토리" },
    { id: "storage", name: "저장 공간", pic: "disk", line: "", words: "용량 디스크 정리 청소 큰 파일 휴지통 캐시 중복 파일 저장소 센스 하드 ssd 남은 공간" },
    { id: "atlas", name: "보관함", pic: "stack", line: "사진, 문서, 링크를 한곳에 모아 둡니다", module: "atlas", words: "자료 모음 태그 라이브러리" },
    { id: "projects", name: "프로젝트", pic: "layouts", line: "함께 쓰는 앱과 파일을 한 번에 엽니다", module: "context", words: "작업 공간 창 배치 저장 복원" },
    { id: "bureau", name: "문서 도구", pic: "notes", line: "문서 내용을 꺼내고 개인정보를 가립니다", module: "bureau", words: "한글 hwp pdf 엑셀 취합 보고서 개인정보 비교" },
    { id: "flow", name: "폴더 자동 정리", pic: "list", line: "새 파일을 정해 둔 폴더로 옮깁니다", module: "flow", words: "다운로드 규칙 분류 중복 파일 이름" },
    { id: "operator", name: "자동 실행", pic: "next", line: "여러 작업을 정해 둔 때에 차례로 실행합니다", module: "operator", words: "자동화 매크로 예약 워크플로 스크립트" },
  ]],
  ["앱", [
    { id: "look", name: "모양", pic: "brightness", line: "", words: "테마 디자인 다크 모드 라이트 모드 외관" },
    { id: "activity", name: "활동 기록", pic: "clock", line: "", words: "로그 내역" },
    { id: "general", name: "일반", pic: "settings", line: "", words: "기타 정보 앱" },
  ]],
] as const satisfies readonly (readonly [string, readonly Page[]])[];

export type PageId = (typeof GROUPS)[number][1][number]["id"];
export const PAGES: readonly (Page & { id: PageId })[] = GROUPS.flatMap(([, pages]) => pages as readonly (Page & { id: PageId })[]);
export const isPage = (v: unknown, mac = false): v is PageId => PAGES.some((p) => p.id === v && !(mac && p.windows));
export const pageOf = (id: PageId): Page => PAGES.find((p) => p.id === id) ?? GROUPS[0][1][0];
/** The names of the other pages that go on and off together with this one. */
export const along = (page: Page, mac = true): string[] => PAGES.filter((p) => page.module && p.module === page.module && p.id !== page.id && (mac ? !p.windows : !p.mac)).map((p) => p.name);

/** The tiles of the first page: every function once, and the page a press goes to. */
export const TILES: readonly [module: string, name: string, page: PageId][] = [
  ["window", "창과 옆 패널", "panel"], ["system", "다이얼과 검색", "dial"], ["focus", "오늘과 타이머", "today"], ["media", "음악 배경화면", "music"], ["file", "파일 변환", "files"], ["shot", "스크린샷", "shot"],
  ["recall", "복사 기록", "recall"], ["context", "프로젝트", "projects"], ["atlas", "보관함", "atlas"], ["bureau", "문서 도구", "bureau"], ["flow", "폴더 자동 정리", "flow"], ["operator", "자동 실행", "operator"],
  ["agent", "AI 사용량", "usage"], ["share", "기기 함께 쓰기", "share"], ["remote", "휴대폰", "remote"], ["keys", "Backspace로 삭제", "keys"],
];

/** Single settings: page, name as it stands there, and other words for it. */
export const SETTINGS: readonly (readonly [page: PageId, name: string, words?: string, windows?: true])[] = [
  ["dock", "macOS Dock", "원래 독 숨기기"], ["dock", "모양", "투명 위젯"], ["dock", "전체 화면에서도 사용", "풀스크린"], ["dock", "Dock 구성", "순서 위젯 추가"], ["dock", "자동으로 숨기기", "독 숨김"],
  ["menubar", "투명도", "메뉴바 배경"], ["menubar", "아이콘과 글자를 한 색으로 표시"], ["menubar", "아이콘 폴더", "숨기기 정리"],
  ["taskbar", "위치", "왼쪽 위 오른쪽 아래"], ["taskbar", "얇게", "작업 표시줄 폭 줄이기 좁게 시계 날짜 세로"], ["taskbar", "자동으로 숨기기", "작업 표시줄 숨김"],
  ["panel", "패널 위치", "왼쪽 오른쪽"], ["panel", "패널 너비", "크기 폭"], ["panel", "패널을 열 화면", "모니터"], ["panel", "전체 화면 앱 위에도 표시", "풀스크린"], ["panel", "고정"], ["panel", "별도 창으로 분리"],
  ["windows", "창을 화면 끝으로 끌어 크기 맞추기", "스냅 드래그 절반"], ["windows", "데스크톱 전환", "스페이스 가상 데스크톱"], ["windows", "모두 원래 위치로", "slide over 정리 되돌리기"],
  ["music", "음악 배경화면", "월페이퍼"], ["music", "앨범 이미지 크기", "커버 표지"], ["music", "노래 이름", "제목 앨범 발매 연도 크게 가사 리모컨 버튼 숨기기"], ["music", "바탕", "흰색 검정 하얀 배경 밝게 색만"], ["music", "앨범 픽셀", "촘촘하게 굵게 해상도 칸"], ["music", "계절 효과", "눈 벚꽃"], ["music", "배경에 넣을 사진"], ["music", "재생 중에만 표시"], ["music", "음악 소리에 맞춰 움직이기", "비트 반응 이퀄라이저"], ["songs", "들은 음악 기록", "재생 내역 히스토리"],
  ["pad", "트랙패드 사용", "터치패드 끄기 켜기"], ["pad", "트랙패드 바깥에서 안으로 쓸기", "slide over 제스처"], ["pad", "세 손가락으로 쓸어내리기", "알림 센터"], ["pad", "트랙패드 가장자리 따라 밀기", "밝기 음량"],
  ["edges", "여는 방법", "한 번 더 밀기 클릭 실수"], ["edges", "옆쪽 가장자리", "슬라이더 패널"], ["edges", "위쪽 모서리에서 다이얼"], ["edges", "위쪽 가운데", "노치 알림 센터 검색"], ["edges", "다른 곳을 누르면 Slide Over 넣기", "닫기"], ["edges", "연결된 모든 화면에서 사용", "모니터 듀얼"],
  ["ring", "오른쪽 버튼을 길게 누르면 링 열기", "우클릭 에어드롭 airdrop 원형"],
  ["dial", "처음에 표시", "음량 밝기 타이머 곡 넘기기 데스크톱"], ["dial", "모양", "빛 눈금"], ["dial", "키보드로 조절할 때 이 앱의 표시 사용", "볼륨 키 hud"], ["dial", "한 칸에 조절할 양", "음량 밝기 단계"], ["dial", "돌리는 방향 반대로"], ["dial", "가장 어두울 때", "화면 어둡게"],
  ["today", "카드", "카드 순서 숨기기 편집 배치"], ["today", "날씨", "도시 지역 기온"], ["today", "맥 캘린더", "일정 달력 연결"], ["today", "구글 캘린더", "일정 달력 연결 iCal 네이버 아웃룩 주소"], ["today", "미리 알림", "할 일 연결 리마인더"], ["today", "일정 파일", "ics"], ["today", "사용 시간 기록", "스크린 타임"], ["today", "보관 기간", "사용 시간"], ["today", "기록하지 않을 앱", "사용 시간 제외"], ["today", "열기 전 확인", "앱 차단 집중 숫자 입력"], ["today", "화면에 띄울 카드", "위젯 떠 있는 pip"],
  ["search", "보기 방식", "목록 원형 모든 앱 파일"], ["search", "파일 찾기", "이름 everything 에브리싱"], ["search", "찾을 범위", "내 파일 모든 파일 숨김 시스템"], ["search", "함께 찾을 폴더", "외장 디스크"], ["search", "선택한 텍스트·파일 사용", "드래그"], ["search", "바로가기", "링크 주소 사이트 폴더"],
  ["files", "도구 순서"], ["files", "내 도구", "프리셋 저장한 설정"],
  ["recall", "복사한 내용 저장", "클립보드"], ["recall", "복사한 파일의 위치도 저장"], ["recall", "보관 기간", "복사 기록"], ["recall", "최대 크기", "용량"], ["recall", "저장하지 않을 앱", "제외 비밀번호"], ["recall", "저장 위치 바꾸기"], ["recall", "검색 색인 다시 만들기"],
  ["projects", "창 자동 배치", "위치 따라가기"],
  ["usage", "사용량 보기", "한도 토큰"], ["usage", "화면에 표시할 위치", "점 가장자리"], ["usage", "높이"], ["usage", "하루 예산", "돈 요금 달러"], ["usage", "Claude Code 연결", "클로드"], ["usage", "답을 기다리면 알림 받기", "작업 알림"], ["usage", "폴더와 도구 이름 표시"], ["usage", "화면에 카드로 띄우기", "작업 상태"],
  ["ai", "이 컴퓨터의 AI", "로컬 올라마"], ["ai", "API 키"], ["ai", "하루 최대 횟수", "제한"],
  ["share", "화면 배치", "모니터 가장자리 마우스 키보드 아이패드 iPad", true], ["share", "새 기기 연결", "페어링 추가"], ["share", "받은 파일 저장 위치", "다운로드 폴더"],
  ["iphone", "아이폰 알림 받기", "블루투스 전화 문자"], ["iphone", "화면에 내용 표시", "숨기기"], ["iphone", "아이폰 화면 받기", "미러링 airplay 에어플레이"], ["iphone", "아이폰 열기", "마우스 키보드 원격 조작"],
  ["remote", "휴대폰 연결 허용"], ["remote", "새 휴대폰 연결", "qr 코드"],
  ["keys", "연습하기"],
  ["look", "화면 모드", "다크 라이트 어둡게 밝게 테마"], ["look", "색", "흑백 주황 파랑 픽셀 팔레트"], ["look", "글자 크기", "폰트 크게"], ["look", "동작 줄이기", "애니메이션 모션"], ["look", "대비 증가", "고대비"], ["look", "기본 설정으로 되돌리기", "초기화"],
  ["general", "처음 안내 다시 보기", "둘러보기 첫인사", true], ["general", "로그인 시 자동으로 열기", "시작 프로그램 부팅"], ["general", "모든 기능 일시 정지", "멈춤"], ["general", "데이터 내보내기", "백업"], ["general", "모든 데이터 삭제 후 종료", "초기화 탈퇴"], ["general", "버전"], ["general", "업데이트 확인", "새 버전 설치", true], ["general", "하루에 한 번 자동으로 확인", "자동 업데이트", true], ["general", "앱 종료", "끄기"],
];

export interface Hit { page: PageId; name: string; /** The page a single setting is on. */ of?: string }
/** What the search field finds, best first: a page by its name, then a setting by its name, then either by other words. */
export function find(query: string, mac = true, most = 12): Hit[] {
  if (!query.trim()) return [];
  const here = PAGES.filter((p) => (mac ? !p.windows : !p.mac));
  const pages = here.map((p) => ({ hit: { page: p.id, name: p.name } as Hit, words: p.words }));
  const settings = SETTINGS.flatMap(([id, name, words = "", windows]) => { const p = mac && windows ? undefined : here.find((x) => x.id === id); return p ? [{ hit: { page: id, name, of: p.name } as Hit, words }] : []; });
  const all = [...filterBy(pages, query, (e) => e.hit.name), ...filterBy(settings, query, (e) => e.hit.name), ...filterBy([...pages, ...settings], query, (e) => e.words)];
  return [...new Set(all.map((e) => e.hit))].slice(0, most);
}
