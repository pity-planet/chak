/** Folders under the names the Finder and the Explorer show for them. */
const KNOWN: Record<string, string> = {
  Desktop: "데스크탑", Documents: "문서", Downloads: "다운로드", Pictures: "사진", Movies: "동영상", Videos: "동영상", Music: "음악", Library: "라이브러리", Applications: "응용 프로그램", Users: "사용자",
};
export const folderName = (name: string) => KNOWN[name] ?? name;
/** A way of folders in one line: the first one by its shown name, the way in between cut out when it is long. */
export function way(place: string, most = 3): string {
  const all = place.split(/[\\/]/).filter(Boolean), start = /^[\\/]/.test(place) ? "/" : "";
  if (!start && all[0]) all[0] = folderName(all[0]);
  return start + (all.length > most ? [all[0], "…", ...all.slice(1 - most)] : all).join(" / ");
}
const PICS = [["notes", "hwp hwpx doc docx rtf txt md pages pdf odt epub"], ["checks", "xls xlsx csv numbers tsv"], ["layouts", "ppt pptx key"], ["crop", "png jpg jpeg webp heic gif tif tiff bmp svg raw arw cr3 nef dng psd ai"], ["play", "mp4 mov m4v avi mkv webm"], ["music", "mp3 wav m4a aac flac aiff ogg mid"], ["drop", "zip 7z rar tar gz dmg pkg iso xip"], ["agent", "js ts py rs swift c h cpp java kt go rb sh json toml yaml yml html css svelte"]] as const;
export function picOf(name: string, folder: boolean) {
  if (folder) return "stack" as const;
  const end = name.split(".").at(-1)?.toLowerCase() ?? "";
  return PICS.find(([, all]) => all.split(" ").includes(end))?.[0] ?? ("notes" as const);
}
const DAY = 86_400_000;
/** When it was, as briefly as it can be said. */
export function when(seconds: number | null, now = Date.now()): string {
  if (!seconds) return "";
  const at = new Date(seconds * 1000), today = new Date(now).setHours(0, 0, 0, 0), back = today - new Date(at).setHours(0, 0, 0, 0);
  if (back <= 0) return "오늘";
  if (back < 1.5 * DAY) return "어제";
  return new Date(now).getFullYear() === at.getFullYear() ? `${at.getMonth() + 1}월 ${at.getDate()}일` : `${at.getFullYear()}. ${at.getMonth() + 1}. ${at.getDate()}.`;
}
