import { expect, test } from "vitest";
import { understand } from "./understand";

/** Friday, 25 December 2026, 10:00. */
const NOW = new Date(2026, 11, 25, 10, 0);
/** One line for each meaning, so that a table can be read. */
function said(line: string, now = NOW): string {
  const m = understand(line, now);
  if (!m) return "nothing";
  const days = (w: boolean[]) => ["월", "화", "수", "목", "금", "토", "일"].filter((_, i) => w[i]).join("");
  switch (m.kind) {
    case "sum": return `sum ${m.text}`;
    case "pomodoro": return m.kind;
    case "timer": return `timer ${m.plan.kind} ${"seconds" in m.plan ? m.plan.seconds : ""}`.trim();
    case "alarm": return `alarm ${m.date?.slice(5) ?? days(m.weekdays)} ${m.time} ${m.label}`.trim();
    case "event": return `event ${m.day.slice(5)} ${m.start ?? "종일"}${m.end ? `-${m.end}` : ""} ${m.title}`;
    case "check": return `check ${m.due ? `${m.due.slice(5)} ` : ""}${m.title}`;
    case "habit": return `habit ${days(m.weekdays)} ${m.title}`;
    case "day": return `day ${m.date} ${m.repeat} ${m.title}`;
    case "note": return `note ${m.text}`;
    case "unfinished": return `unfinished ${m.of}`;
  }
}
const table = (name: string, rows: [string, string][]) => test.each(rows)(`${name}: %s`, (line, meant) => { expect(said(line)).toBe(meant); });

table("appointments", [
  ["내일 3시 회의", "event 12-26 15:00 회의"],
  ["내일 오전 9시 30분 치과", "event 12-26 09:30 치과"],
  ["내일 9시 회의", "event 12-26 09:00 회의"],
  ["회의 내일 3시", "event 12-26 15:00 회의"],
  ["내일 오후 3시에 팀 회의", "event 12-26 15:00 팀 회의"],
  ["모레 14:30 면접", "event 12-27 14:30 면접"],
  ["3시 회의", "event 12-25 15:00 회의"],
  ["9시 회의", "event 12-25 21:00 회의"],
  ["11시 회의", "event 12-25 11:00 회의"],
  ["오늘 저녁 7시 약속", "event 12-25 19:00 약속"],
  ["내일 7시 저녁 약속", "event 12-26 19:00 저녁 약속"],
  ["내일 7시 아침 운동", "event 12-26 07:00 아침 운동"],
  ["금요일 3시 반 병원", "event 12-25 15:30 병원"],
  ["월요일 10시 주간 회의", "event 12-28 10:00 주간 회의"],
  ["다음 주 화요일 2시 미팅", "event 12-29 14:00 미팅"],
  ["다음주 금요일 저녁 6시 회식", "event 01-01 18:00 회식"],
  ["이번 주 토요일 정오 결혼식", "event 12-26 12:00 결혼식"],
  ["1월 3일 11시 세미나", "event 01-03 11:00 세미나"],
  ["1/3 11시 세미나", "event 01-03 11:00 세미나"],
  ["2027년 3월 2일 9시 개강", "event 03-02 09:00 개강"],
  ["2027-03-02 13:00 수업", "event 03-02 13:00 수업"],
  ["28일 4시 상담", "event 12-28 16:00 상담"],
  ["3일 4시 상담", "event 01-03 16:00 상담"],
  ["내일 3시~5시 워크숍", "event 12-26 15:00-17:00 워크숍"],
  ["내일 3시부터 4시 반까지 회의", "event 12-26 15:00-16:30 회의"],
  ["내일 14:00-15:30 발표", "event 12-26 14:00-15:30 발표"],
  ["내일 11시부터 1시까지 점심 모임", "event 12-26 11:00-13:00 점심 모임"],
  ["내일 3시 회의 1시간", "event 12-26 15:00-16:00 회의"],
  ["내일 3시 회의 1시간 반 동안", "event 12-26 15:00-16:30 회의"],
  ["내일 두 시 회의", "event 12-26 14:00 회의"],
  ["내일 열두시 점심", "event 12-26 12:00 점심"],
  ["내일 강남역에서 3시 약속", "event 12-26 15:00 강남역에서 약속"],
  ["내일 3시 병원 가기", "event 12-26 15:00 병원 가기"],
  ["내일 휴가", "event 12-26 종일 휴가"],
  ["12월 31일 송년회", "event 12-31 종일 송년회"],
  ["내일 축구 경기", "event 12-26 종일 축구 경기"],
  ["내일 3시", "event 12-26 15:00 일정"],
  ["오늘 밤 12시 배포", "event 12-26 00:00 배포"],
  ["오늘 밤 1시 배포", "event 12-26 01:00 배포"],
  ["이틀 뒤 2시 미팅", "event 12-27 14:00 미팅"],
  ["일주일 뒤 여행", "event 01-01 종일 여행"],
  ["내일 3시 회의 잡아 줘", "event 12-26 15:00 회의"],
  ["내일 3시에 회의 추가해 줘", "event 12-26 15:00 회의"],
  ["내일 3시에 회의 있어", "event 12-26 15:00 회의"],
  ["저녁 약속 7시", "event 12-25 19:00 저녁 약속"],
  ["3:30 통화", "event 12-25 15:30 통화"],
  ["다음 달 5일 건강검진", "event 01-05 종일 건강검진"],
]);

table("things to do", [
  ["우유 사기", "check 우유 사기"],
  ["보고서", "check 보고서"],
  ["내일 우유 사기", "check 12-26 우유 사기"],
  ["금요일까지 보고서 내기", "check 12-25 보고서 내기"],
  ["내일까지 보고서", "check 12-26 보고서"],
  ["내일 6시까지 보고서 보내기", "check 12-26 보고서 보내기"],
  ["10분 회의 준비", "check 10분 회의 준비"],
  ["역시 다시 해 보기", "check 역시 다시 해 보기"],
  ["시계 고치기", "check 시계 고치기"],
  ["3시간 푹 자기", "check 3시간 푹 자기"],
  ["일요일의 책 읽기", "check 일요일의 책 읽기"],
  ["오늘의 집 주문하기", "check 오늘의 집 주문하기"],
  ["010-1234-5678 전화", "check 010-1234-5678 전화"],
  ["010-1234-5678", "check 010-1234-5678"],
  ["사과 3개", "check 사과 3개"],
  ["할 일 우유 사기", "check 우유 사기"],
  ["우유 사기 추가해 줘", "check 우유 사기"],
  ["2월 30일 이상한 날", "check 2월 30일 이상한 날"],
  ["25:00 이상한 시각", "check 25:00 이상한 시각"],
  ["buy milk", "check buy milk"],
  ["2027", "check 2027"],
  ["12/", "check 12/"],
]);

table("timers", [
  ["10분", "timer countdown 600"],
  ["10분 타이머", "timer countdown 600"],
  ["타이머 10분", "timer countdown 600"],
  ["1시간 30분", "timer countdown 5400"],
  ["1시간 반", "timer countdown 5400"],
  ["1.5시간", "timer countdown 5400"],
  ["90초", "timer countdown 90"],
  ["3분 30초 타이머", "timer countdown 210"],
  ["십오 분", "timer countdown 900"],
  ["한 시간", "timer countdown 3600"],
  ["반 시간", "timer countdown 1800"],
  ["25분 집중", "timer countdown 1500"],
  ["10분 쉬기", "timer countdown 600"],
  ["5분 휴식", "timer countdown 300"],
  ["10분 타이머 맞춰 줘", "timer countdown 600"],
  ["10분 뒤에 알려 줘", "timer countdown 600"],
  ["스톱워치", "timer stopwatch"],
  ["지금부터 20분", "timer countdown 1200"],
  ["2시간 뒤", "timer countdown 7200"],
  ["뽀모도로", "pomodoro"],
  ["뽀모도로 시작", "pomodoro"],
  ["pomodoro", "pomodoro"],
  ["타이머", "unfinished timer"],
]);

table("alarms", [
  ["7시 30분 알람", "alarm 12-25 19:30"],
  ["오전 7시 30분 알람", "alarm 12-26 07:30"],
  ["11시 알람", "alarm 12-25 11:00"],
  ["알람 7:30", "alarm 12-25 19:30"],
  ["07:30 알람", "alarm 12-26 07:30"],
  ["내일 7시 알람", "alarm 12-26 07:00"],
  ["월요일 6시 30분 알람", "alarm 12-28 06:30"],
  ["내일 7시에 깨워 줘", "alarm 12-26 07:00"],
  ["매일 7시 알람", "alarm 월화수목금토일 07:00"],
  ["평일 7시 알람", "alarm 월화수목금 07:00"],
  ["주말마다 9시 알람", "alarm 토일 09:00"],
  ["매주 월수금 6시 알람", "alarm 월수금 06:00"],
  ["매일 9시 약 먹기", "alarm 월화수목금토일 09:00 약 먹기"],
  ["매일 3시 물 주기", "alarm 월화수목금토일 15:00 물 주기"],
  ["30분 뒤 전화하기", "alarm 12-25 10:30 전화하기"],
  ["1시간 뒤에 빨래 널기", "alarm 12-25 11:00 빨래 널기"],
  ["2시 30분", "alarm 12-25 14:30"],
  ["8시 출발 알람", "alarm 12-25 20:00 출발"],
  ["알람", "unfinished alarm"],
  ["자정 알람", "alarm 12-26 00:00"],
]);

table("sums", [
  ["12*3", "sum 12*3"],
  ["12*3=", "sum 12*3"],
  ["12 x 3", "sum 12 * 3"],
  ["12×(3+4)", "sum 12×(3+4)"],
  ["5000+10%", "sum 5000+10%"],
  ["1,200/4", "sum 1,200/4"],
  ["-3+5", "sum -3+5"],
  ["32평 m2", "sum 32평 m2"],
  ["5km mi", "sum 5km mi"],
  ["sqrt(16)", "sum sqrt(16)"],
]);

table("days, habits and notes", [
  ["수능 디데이 11월 18일", "day 2027-11-18 none 수능"],
  ["설날 D-day 2/7", "day 2027-02-07 none 설날"],
  ["엄마 생일 3월 4일", "day 2027-03-04 yearly 엄마 생일"],
  ["매일 물 마시기", "habit 월화수목금토일 물 마시기"],
  ["평일마다 영어 공부", "habit 월화수목금 영어 공부"],
  ["매주 월요일 분리수거", "habit 월 분리수거"],
  ["메모 회의실 비밀번호 바뀜", "note 회의실 비밀번호 바뀜"],
  ["메모: 오늘 3시 이야기", "note 오늘 3시 이야기"],
]);

test("nothing in, nothing out", () => { expect([understand("", NOW), understand("   ", NOW)]).toEqual([null, null]); });

test("at other hours and at the end of a month", () => {
  const at = (h: number, m = 0, d = 25) => new Date(2026, 11, d, h, m);
  expect(said("7시 30분 알람", at(22))).toBe("alarm 12-26 07:30");
  expect(said("7시 30분 알람", at(6))).toBe("alarm 12-25 07:30");
  expect(said("3시 회의", at(17))).toBe("event 12-26 15:00 회의");
  expect(said("오늘 3시 회의", at(17))).toBe("event 12-25 15:00 회의");
  expect(said("30분 뒤 전화하기", at(23, 45))).toBe("alarm 12-26 00:15 전화하기");
  expect(said("내일 회의", at(10, 0, 31))).toBe("event 01-01 종일 회의");
  expect(said("주말 등산", at(10, 0, 27))).toBe("event 12-27 종일 등산");
  expect(said("다음 달 31일 정산", at(10, 0, 31))).toBe("event 01-31 종일 정산");
});

test("a day that is written stays that day whatever stands around it", () => {
  for (const [line, day] of [["오늘 회의", "2026-12-25"], ["내일 회의", "2026-12-26"], ["모레 회의", "2026-12-27"], ["글피 회의", "2026-12-28"], ["내일모레 회의", "2026-12-27"]] as const) {
    const m = understand(line, NOW);
    expect(m?.kind === "event" && m.day, line).toBe(day);
  }
});
