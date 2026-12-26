"""바탕화면 장면의 CPU·메모리를 잰다. 약 45초. 사용법: python3 -I scripts/perf_ambient.py <앱.app> <알림 스크립트.js> [결과.json]
데모 저장소에서 음악 모듈과 장면이 켜져 있어야 한다. 음악은 재생하지 않고 같은 형식의 시험 알림만 보낸다."""
import json, re, runpy, subprocess, sys, time, ctypes, os
app, note = sys.argv[1], sys.argv[2]
libc = ctypes.CDLL(None); resp = libc.responsibility_get_pid_responsible_for_pid
def webkit():
    return {int(l.split(None, 1)[0]) for l in subprocess.check_output(["ps", "-axo", "pid=,comm="], text=True).splitlines() if "com.apple.WebKit." in l}
def cpu(pids):
    t = 0.0
    for line in subprocess.run(["ps", "-o", "time=", "-p", ",".join(map(str, pids))], capture_output=True, text=True).stdout.split():
        p = [float(x) for x in re.split(r"[-:]", line)]
        t += sum(v * m for v, m in zip(reversed(p), (1, 60, 3600, 86400)))
    return t
def mem(pids):
    text = subprocess.run(["footprint", *sum((["-p", str(p)] for p in pids), [])], capture_output=True, text=True).stdout
    u = {"KB": 1 / 1024, "MB": 1, "GB": 1024}
    return round(sum(float(v) * u[k] for v, k in re.findall(r"^\S.*\[\d+\].*?Footprint:\s+([\d.]+) (KB|MB|GB)", text, re.M)), 1)
before = webkit()
subprocess.run(["open", "-g", "-n", app, "--args", "--demo"], check=True); time.sleep(4)
pid = int(subprocess.check_output(["pgrep", "-f", "MacOS/operating-layer --demo"], text=True).split()[0])
pids = [pid] + [p for p in webkit() - before if resp(p) in (pid, resp(pid))]
def sample(state, seconds=12):
    subprocess.run(["osascript", "-l", "JavaScript", note, state, "시험 곡", "시험 연주자"], check=True); time.sleep(2)
    a, t = cpu(pids), time.monotonic(); time.sleep(seconds)
    return round((cpu(pids) - a) / (time.monotonic() - t) * 100, 2)
r = {"processes": len(pids), "playingCpuPercentOfOneCore": sample("Playing"), "pausedCpuPercentOfOneCore": sample("Paused"), "footprintMB": mem(pids)}
subprocess.run(["kill", str(pid)])
print(json.dumps(r, ensure_ascii=False))
if len(sys.argv) > 3:
    open(sys.argv[3], "w").write(json.dumps(r, indent=1) + "\n")
