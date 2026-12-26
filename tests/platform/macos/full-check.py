# 전체 화면 시험의 결과를 읽는다. 창의 자리와 개수만 들어 있다.
import collections, json, sys
rows = json.load(open(sys.argv[1]))
keys = rows.pop(0)
if rows[0].get("stopped"): sys.exit("시험하지 못함: " + rows[0]["stopped"])
if not rows[0]["full"]: sys.exit("전체 화면이 되지 않음: " + str(rows[0]))
bad = 0
tests = [r for r in rows if "what" in r]
for r in tests:
    out, full = r["wants out"], r["wants full"]
    why = [w for w, on in (
        ("오류 " + str(r["wrong"]), r["wrong"]),
        ("엉뚱한 화면", r["full"] != full or (not full and not r["at home"])),
        ("나와 있지 않음", out and not r["out"]),
        ("들어가지 않음", not out and r["out"]),
        ("그림이 없음", out and full and not r["picture"]),
        ("맨 위가 아님: " + r["top"], out and (r["top"] != "ours" if full else not r["above"])),
        ("앱 자신의 창이 아님", out and not full and not r["here"]),
        ("넣었는데 앱이 키보드를 가짐", not out and r["front"] == "app" and r["app"].count("several") == 0),
        ("넣은 뒤 전체 화면 앱에 키보드가 없음: " + r["front"], not out and full and (r["front"] != "host" or r["has keys"])),
        ("앱 창이 남음 " + str(r["windows"]), not out and r["windows"]),
        ("우리 그림이 남음 " + str(r["own"]), not out and r["own"]),
    ) if on]
    # 가만히 있는 창은 첫 그림 하나뿐이므로, 새로 나왔을 때만 센다.
    if out and full and r["what"] != "after pressing and writing" and not r["new frames"]: why.append("그림이 비어 있음")
    if why: print("문제", r["app"], "|", r["what"], "|", *why); bad += 1
print("처음에 전체 화면 앱이 앞에", rows[1]["front at first"])
for r in rows:
    if "pressed" in r:
        ok = r["pressed"] == 1 and r["typed"] == r["wants typed"] and r["still full"]
        print("누르고 쓰기", "됨" if ok else "문제 " + str(r)); bad += not ok
    if "next" in r:
        ok = not r["next"] and r["out"] and r["picture"] and r["full"]
        print("다음 앱", r["which"], "됨" if ok else "문제 " + str(r)); bad += not ok
last = rows[-1]
print("Control·Command가 눌린 줄 아는가: 처음", keys["held before"], "놓은 뒤", keys["held"], "끝", last["held"])
if keys["held"] or last["held"]: bad += 1
if last["own"] or not last["at home"] or not last["stayed full"]: print("문제: 놓아준 뒤", last); bad += 1
near = lambda a, b: a is None or (b is not None and all(abs(a[k] - b[k]) < 3 for k in "xywh"))
for a, b in zip([rows[0]["host"], *rows[0]["before"]], [last["host"], *last["after"]]):
    if not near(a, b): print("문제: 처음 자리가 아님", a, b); bad += 1
print("횟수", dict(collections.Counter(r["app"] for r in tests)))
print("문제", bad, "/", len(tests)); sys.exit(bool(bad))
