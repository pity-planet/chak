"""실제 앱 프로세스를 실행해 시작 시간, 표시 지연, 메모리, CPU를 잰다. 약 1분.

사용법: python3 -I scripts/perf.py <실행 파일> [결과.json] [--slide]
창이 30번 나타났다 사라진다. 사용자 데이터는 쓰지 않는다(별도 perf 폴더).
WebKit 프로세스는 부모가 launchd다. 실행 전에 없었고 OS가 기록한 책임 프로세스가 우리 앱과 같은 것만 합산한다.
"""
import ctypes, json, os, platform, re, statistics, subprocess, sys, time

args = [a for a in sys.argv[1:] if a != "--slide"]
slide = ["--perf-slide"] if "--slide" in sys.argv else []
exe, out = args[0], (args[1] if len(args) > 1 else None)
libc = ctypes.CDLL(None)
responsible = libc.responsibility_get_pid_responsible_for_pid

def webkit_pids():
    lines = subprocess.check_output(["ps", "-axo", "pid=,comm="], text=True).splitlines()
    return {int(l.split(None, 1)[0]) for l in lines if "com.apple.WebKit." in l}

def tree(pid):
    owner = responsible(pid)
    return [pid] + sorted(p for p in webkit_pids() - existing if responsible(p) in (pid, owner))

def cpu_seconds(pids):
    total = 0.0
    for line in subprocess.run(["ps", "-o", "time=", "-p", ",".join(map(str, pids))], capture_output=True, text=True).stdout.split():
        parts = [float(x) for x in re.split(r"[-:]", line)]
        total += sum(v * m for v, m in zip(reversed(parts), (1, 60, 3600, 86400)))
    return total

def footprint_mb(pids):
    """phys_footprint: 활성 상태 보기의 '메모리'와 같은 값. RSS는 공유 메모리를 중복 계산한다."""
    text = subprocess.run(["footprint", *sum((["-p", str(p)] for p in pids), [])], capture_output=True, text=True).stdout
    unit = {"KB": 1 / 1024, "MB": 1, "GB": 1024}
    found = re.findall(r"^\S.*\[(\d+)\].*?Footprint:\s+([\d.]+) (KB|MB|GB)", text, re.M)
    return {int(p): round(float(v) * unit[u], 1) for p, v, u in found}

def rss_mb(pids):
    r = subprocess.run(["ps", "-o", "rss=", "-p", ",".join(map(str, pids))], capture_output=True, text=True).stdout.split()
    return round(sum(map(int, r)) / 1024, 1)

def sample(pid, seconds, webview):
    pids = tree(pid)
    if webview != (len(pids) > 1):
        sys.exit(f"웹뷰 프로세스를 잘못 찾았습니다: {len(pids)}개. 메모리 값을 믿을 수 없습니다.")
    c0, t0 = cpu_seconds(pids), time.monotonic()
    time.sleep(seconds)
    c1, dt = cpu_seconds(pids), time.monotonic() - t0
    fp = footprint_mb(pids)
    return {"processes": len(pids), "footprintMB": round(sum(fp.values()), 1), "footprintEach": sorted(fp.values(), reverse=True),
            "rssSumMB": rss_mb(pids), "cpuPercentOfOneCore": round((c1 - c0) / dt * 100, 2),
            "cpuPercentOfMachine": round((c1 - c0) / dt * 100 / os.cpu_count(), 3), "sampledSeconds": round(dt, 1)}

result = {"machine": platform.machine(), "macOS": platform.mac_ver()[0], "cores": os.cpu_count(), "exeBytes": os.path.getsize(exe)}

# 1. 트레이만 있는 상태: 창을 한 번도 열지 않는다. 시험 때 켜 둔 기능이 섞이지 않게 perf 저장소를 쓴다.
existing = webkit_pids()
p = subprocess.Popen([exe, "--perf", "--perf-idle"], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
time.sleep(4)
if p.poll() is not None:
    sys.exit("앱이 바로 끝났습니다. 이미 실행 중인지 확인하세요: " + p.stderr.read())
result["trayOnly"] = sample(p.pid, 10, False)
p.terminate(); p.wait(10)

# 2. 표시 지연 30회, 이어서 숨긴 상태의 유휴 값
existing = webkit_pids()
p = subprocess.Popen([exe, "--perf", *slide], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
json.loads(p.stdout.readline())
result["cycles"] = json.loads(p.stdout.readline())
time.sleep(3)
result["hiddenAfterUse"] = sample(p.pid, 20, True)
p.terminate(); p.wait(10)

text = json.dumps(result, ensure_ascii=False, indent=1)
print(text)
if out:
    with open(out, "w", encoding="utf-8") as f:
        f.write(text + "\n")
