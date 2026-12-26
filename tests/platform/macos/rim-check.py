# 누른 뒤 테두리가 한 번 꺼졌다 켜지는 것까지는 괜찮고, 그보다 많으면 깜빡임이다.
import json, sys
bad = 0
for r in json.load(open(sys.argv[1])):
    rows = r.get("then") or r.get("at rest")
    if rows is None: print(r); continue
    turns = {k: sum(a[k] != b[k] for a, b in zip(rows, rows[1:])) for k in ("rim", "picture", "window on top")}
    name = f'{r.get("pressed", "가만히")} {r.get("window", "")}'
    # 카드 앱 자신의 다른 창이 위로 올 때만 테두리가 물러난다.
    own = r.get("pressed", "").count("several") and "same" in sys.argv
    flickers = turns["picture"] > 2 or (turns["rim"] > 0 and not own) or not (own or rows[-1]["window on top"])
    # 카드 앱의 다른 창에 가려 물러났던 테두리는 다음 누름에서 돌아온다.
    if turns["rim"] == 1 and not rows[0]["rim"] and rows[-1]["rim"]: flickers = False
    if r.get("window") is not None and r["pressed"] == "our own window" and not r["by hand"]: flickers = True
    bad += flickers
    print("문제" if flickers else "됨", name, "직접 누름" if r.get("by hand", True) else "불러냄", turns, "끝:", {k: rows[-1][k] for k in turns}, "마지막 변화", rows[-1]["ms"], "ms", {k: r[k] for k in ("ours in front",) if k in r})
print("문제", bad); sys.exit(bool(bad))
