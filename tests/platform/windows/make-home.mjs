// A home made up for the tests of finding files and of the disk, as in tests/platform/macos/find.sh. usage: node make-home.mjs <new folder>
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const home = process.argv[2];
if (!home || existsSync(home)) throw new Error("a folder that does not exist yet");
const files = {
  "Documents/일/보고서 최종.hwp": 0.2, "Documents/일/보고서 초안.hwp": 0.1, "Documents/일/2026 예산.xlsx": 0.3, "Documents/집/임대 계약서.pdf": 2.4, "Documents/집/설명서.pdf": 6,
  "Pictures/여행/바다.jpg": 4, "Pictures/여행/숲.jpg": 5, "Pictures/산책.jpg": 3, "Movies/긴 영상.mov": 60, "Movies/짧은 영상.mp4": 14, "Movies/편집/조각 1.mov": 9, "Movies/편집/조각 2.mov": 7,
  "Music/연습 녹음.wav": 12, "Downloads/설치.dmg": 11, "Downloads/설치 파일.msi": 9, "Downloads/자료.zip": 8, "작업/웹/node_modules/pkg/a.js": 22, "작업/웹/src/main.ts": 0.05, "작업/사진 원본/한 장.raw": 18,
  "AppData/Local/Packages/시험 앱/cache.db": 25, "AppData/Local/Kakao/chat.db": 5, "AppData/Local/Temp/임시.tmp": 3,
};
const put = (path, data) => { const p = join(home, path); mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, data); };
for (const [path, size] of Object.entries(files)) put(path, randomBytes(Math.ceil(size * 1e6)));
const film = readFileSync(join(home, "Movies/긴 영상.mov"));
put("Downloads/긴 영상 (1).mov", film);
put("Desktop/긴 영상 복사본.mov", film);
film[film.length >> 1] ^= 1;
put("작업/거의 같은 영상.mov", film);
