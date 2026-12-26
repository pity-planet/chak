/** Places people look up, by the names they have here. Every other time zone goes by its own name. */
const CITIES: Record<string, string> = {
  "Asia/Seoul": "서울", "Asia/Tokyo": "도쿄", "Asia/Shanghai": "상하이", "Asia/Hong_Kong": "홍콩", "Asia/Taipei": "타이베이", "Asia/Singapore": "싱가포르", "Asia/Bangkok": "방콕", "Asia/Ho_Chi_Minh": "호찌민", "Asia/Manila": "마닐라", "Asia/Jakarta": "자카르타",
  "Asia/Kolkata": "뉴델리", "Asia/Dubai": "두바이", "Asia/Riyadh": "리야드", "Asia/Tashkent": "타슈켄트", "Asia/Ulaanbaatar": "울란바토르", "Europe/Istanbul": "이스탄불", "Europe/Moscow": "모스크바", "Europe/Athens": "아테네", "Africa/Cairo": "카이로", "Africa/Johannesburg": "요하네스버그",
  "Europe/Berlin": "베를린", "Europe/Paris": "파리", "Europe/Rome": "로마", "Europe/Madrid": "마드리드", "Europe/Zurich": "취리히", "Europe/Vienna": "빈", "Europe/Amsterdam": "암스테르담", "Europe/Stockholm": "스톡홀름", "Europe/London": "런던", "Atlantic/Reykjavik": "레이캬비크",
  "America/Sao_Paulo": "상파울루", "America/New_York": "뉴욕", "America/Toronto": "토론토", "America/Chicago": "시카고", "America/Denver": "덴버", "America/Los_Angeles": "로스앤젤레스", "America/Vancouver": "밴쿠버", "America/Mexico_City": "멕시코시티", "Pacific/Honolulu": "호놀룰루", "Australia/Sydney": "시드니", "Pacific/Auckland": "오클랜드",
};
export const cityOf = (zone: string): string => CITIES[zone] ?? zone.split("/").at(-1)?.replaceAll("_", " ") ?? zone;
/** Those with a name here, by that name. */
export const KNOWN: readonly string[] = Object.keys(CITIES).sort((a, b) => cityOf(a).localeCompare(cityOf(b), "ko"));
/** All others the system knows, for the rest of the world. */
export const OTHERS: readonly string[] = Intl.supportedValuesOf("timeZone").filter((z) => !(z in CITIES));
export const isZone = (zone: string): boolean => KNOWN.includes(zone) || OTHERS.includes(zone);
