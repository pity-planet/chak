"""이미 켜져 있는 앱을 건드리지 않고 메모리와 CPU만 잰다.

사용법: python3 -I scripts/measure_running.py [초]
WebKit 프로세스는 OS가 기록한 책임 프로세스가 우리 앱인 것만 합산한다.
"""
import ctypes, json, re, subprocess, sys, time

seconds = int(sys.argv[1]) if len(sys.argv) > 1 else 60
responsible = ctypes.CDLL(None).responsibility_get_pid_responsible_for_pid
lines = subprocess.check_output(["ps", "-axo", "pid=,comm="], text=True).splitlines()
procs = [(int(l.split(None, 1)[0]), l.split(None, 1)[1]) for l in lines]
app = [p for p, c in procs if c.endswith("dev-app/Operating Layer.app/Contents/MacOS/operating-layer")
       or c.startswith("/Applications/Operating Layer.app/Contents/MacOS/")]
if len(app) != 1:
    sys.exit(f"켜져 있는 앱을 하나로 정하지 못했습니다: {app}")
pids = app + [p for p, c in procs if "com.apple.WebKit." in c and responsible(p) == app[0]]

def cpu():
    total = 0.0
    for t in subprocess.check_output(["ps", "-o", "time=", "-p", ",".join(map(str, pids))], text=True).split():
        total += sum(float(v) * m for v, m in zip(reversed(re.split("[-:]", t)), (1, 60, 3600, 86400)))
    return total

c0, t0 = cpu(), time.monotonic()
time.sleep(seconds)
used, dt = cpu() - c0, time.monotonic() - t0
text = subprocess.check_output(["footprint", *sum((["-p", str(p)] for p in pids), [])], text=True, stderr=subprocess.DEVNULL)
unit = {"KB": 1 / 1024, "MB": 1, "GB": 1024}
each = [round(float(v) * unit[u], 1) for v, u in re.findall(r"^\S.*\[\d+\].*?Footprint:\s+([\d.]+) (KB|MB|GB)", text, re.M)]
print(json.dumps({"processes": len(pids), "footprintMB": round(sum(each), 1), "each": each,
                  "cpuPercentOfOneCore": round(used / dt * 100, 2), "seconds": round(dt)}, ensure_ascii=False))
