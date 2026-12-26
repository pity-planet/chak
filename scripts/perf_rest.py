"""가만히 두었을 때 화면마다 CPU와 메모리를 얼마나 쓰는지 잰다. 화면 하나에 약 15초. 데모 저장소만 쓴다.
사용법: python3 -I scripts/perf_rest.py <시험용 앱.app> <커버 그림.png> [today timer dock dock-timer scene closed]
장면에서 어떤 부분이 무거운지 보려면 scene:.grain처럼 뺄 부분의 선택자를 붙인다."""
import ctypes, json, re, subprocess, sys, time
app, cover, states = sys.argv[1], sys.argv[2], sys.argv[3:] or ["today", "timer", "dock", "dock-timer", "scene", "closed"]
owner = ctypes.CDLL(None).responsibility_get_pid_responsible_for_pid
def ps(*a): return subprocess.run(["ps", *a], capture_output=True, text=True).stdout
def cpu(pids):
    total = 0.0
    for t in ps("-o", "time=", "-p", ",".join(map(str, pids))).split():
        total += sum(float(v) * m for v, m in zip(reversed(re.split("[-:]", t)), (1, 60, 3600, 86400)))
    return total
for one in states:
    state, _, without = one.partition(":")
    subprocess.run(["open", "-g", "-n", app, "--args", "--demo", "--rest-test", state, cover, *([without] if without else [])], check=True)
    time.sleep(7)
    lines = [l.split(None, 1) for l in ps("-axo", "pid=,args=").splitlines()]
    main = [int(p) for p, c in lines if f"--demo --rest-test {state} " in c and "MacOS/operating-layer" in c]
    if len(main) != 1: sys.exit(f"시험용 앱을 찾지 못했습니다: {main}")
    pids = main + [int(p) for p, c in lines if "com.apple.WebKit." in c and owner(int(p)) == main[0]]
    a, t = cpu(pids), time.monotonic(); time.sleep(6)
    used = (cpu(pids) - a) / (time.monotonic() - t) * 100
    text = subprocess.run(["footprint", *sum((["-p", str(p)] for p in pids), [])], capture_output=True, text=True).stdout
    unit = {"KB": 1 / 1024, "MB": 1, "GB": 1024}
    each = [round(float(v) * unit[u]) for v, u in re.findall(r"^\S.*\[\d+\].*?Footprint:\s+([\d.]+) (KB|MB|GB)", text, re.M)]
    print(json.dumps({"state": one, "cpuPercentOfOneCore": round(used, 1), "footprintMB": sum(each), "each": each}), flush=True)
    subprocess.run(["kill", str(main[0])]); time.sleep(1)
