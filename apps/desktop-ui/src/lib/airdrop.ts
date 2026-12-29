import type { AirDrop } from "./api";
import { score } from "./search";

export function airSwitch(state: AirDrop["air"] | undefined, pending: boolean | null) {
  const progress = pending ?? (state === "starting" ? true : state === "ending" ? false : null);
  return {
    checked: progress ?? (state === "on"),
    busy: progress !== null,
    message: progress === null ? "" : progress ? "에어드롭 켜는 중…" : "에어드롭 끄는 중…",
  };
}

export function airActions(air: Pick<AirDrop, "ready" | "air"> | null) {
  return [true, false].map((on) => {
    const same = air?.ready && (on ? air.air === "on" : air.air === "standby" || air.air === "off");
    const detail = air && !air.ready ? "설정 › 아이폰에서 먼저 준비하세요" : same ? (on ? "이미 켜져 있습니다" : "이미 꺼져 있습니다") : air?.air === "starting" ? "연결 중" : "";
    return { id: on ? "airdrop-on" : "airdrop-off", label: on ? "에어드롭 켜기" : "에어드롭 끄기", detail, on };
  });
}

export function airScore(query: string, label: string) {
  return score(query.normalize("NFC").replace(/airdrop|에어드랍/i, "에어드롭"), label);
}

/** Allow time to start the radio separately from the search. */
export function airSearch(air: Pick<AirDrop, "ready" | "air">, first: boolean, elapsed: number) {
  if (!air.ready) return "setup";
  if (first && (air.air === "off" || air.air === "standby")) return "start";
  if (air.air === "ending" || air.air === "off") return "failed";
  if (air.air !== "on") return "wait";
  return elapsed >= 30000 ? "done" : "look";
}
