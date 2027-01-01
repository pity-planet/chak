"""배포물에 들어가는 라이브러리의 라이선스 목록을 만든다. 사용법: python3 -I scripts/licenses.py <결과.txt>
개발·시험 때만 쓰는 것은 빼고, macOS와 Windows 앱에 실제로 링크되는 것만 넣는다. 허용 목록 밖의 라이선스가 있으면 실패한다."""
import json, pathlib, re, subprocess, sys
OK = {"MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "Unlicense", "CC0-1.0",
      "Unicode-3.0", "BSL-1.0", "MIT-0", "MPL-2.0", "NCSA", "bzip2-1.0.6"}
found = {}
# 둘째 인자로 한쪽 시스템만 고를 수 있다.
for target in sys.argv[2:] or ("aarch64-apple-darwin", "x86_64-pc-windows-msvc"):
    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]))
    packages, nodes = {p["id"]: p for p in meta["packages"]}, {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo = [p["id"] for p in meta["packages"] if p["name"] == "operating-layer"]
    while todo:
        i = todo.pop()
        if (i, target) in found:
            continue
        found[(i, target)] = packages[i]
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
libs = {(p["name"], p["version"]): p for p in found.values() if p["source"]}
def allowed(text):
    text = text.replace("/", " OR ")
    # "A OR B": 하나면 된다. "A AND B": 모두 필요하다.
    return any(all(x.strip(" ()") in OK for x in re.split(r"\bAND\b", part)) for part in re.split(r"\bOR\b", text.replace("(", "").replace(")", "")))
bad = [f"{n} {v}: {p['license']}" for (n, v), p in libs.items() if not p["license"] or not allowed(p["license"])]
if bad:
    sys.exit("확인이 필요한 라이선스:\n" + "\n".join(bad))
out = ["이 프로그램이 사용하는 공개 소프트웨어", ""]
texts = {}
for (n, v), p in sorted(libs.items()):
    out.append(f"{n} {v} — {p['license']} — {p.get('repository') or 'https://crates.io/crates/' + n}")
    for f in sorted(pathlib.Path(p["manifest_path"]).parent.iterdir()):
        if f.is_file() and re.match(r"(?i)(licen[sc]e|copying|notice|copyright)", f.name):
            texts.setdefault(f.read_text(encoding="utf-8", errors="replace").strip(), []).append(f"{n} {v}")
ui = pathlib.Path("apps/desktop-ui/node_modules")
for name in ("svelte", "@tauri-apps/api"):
    j = json.loads((ui / name / "package.json").read_text())
    out.append(f"{name} {j['version']} — {j['license']} — npm")
    for f in (ui / name).iterdir():
        if re.match(r"(?i)licen[sc]e", f.name):
            texts.setdefault(f.read_text(encoding="utf-8").strip(), []).append(name)
for text, who in texts.items():
    out += ["", "=" * 80, ", ".join(sorted(set(who))), "-" * 80, text]
pathlib.Path(sys.argv[1]).write_text("\n".join(out) + "\n", encoding="utf-8")
print(len(libs) + 2, "개 라이브러리,", len(texts), "가지 라이선스 문서")
