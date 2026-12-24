"""TEMPORARY (PR #527): find what the hosted Mac spends the transcription time on. Not to be merged."""
import json, os, subprocess, sys, threading, time
from pathlib import Path

T0 = time.monotonic()
LOCK = threading.Lock()


def say(tag, text):
    with LOCK:
        for line in text.rstrip().splitlines():
            print(f"DIAG {time.monotonic() - T0:6.1f} {tag}: {line[:230]}", flush=True)


def sh(*cmd, timeout=60):
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, errors="replace")
        return r.stdout or r.stderr
    except Exception as e:  # diagnostics never stop the run
        return repr(e)


def top():
    out = sh("top", "-l", "2", "-s", "2", "-n", "7", "-o", "cpu", "-stats", "pid,command,cpu,th,state")
    last = out[out.rfind("Processes:"):]
    keep = [l for l in last.splitlines() if l.startswith(("CPU usage", "Load Avg", "PhysMem"))]
    rows = last[last.find("PID "):].splitlines()[1:]
    say("top", " | ".join(keep))
    say("top", " ; ".join(" ".join(r.split()) for r in rows if r.strip()))


def stacks(pid, name, seconds=4):
    f = f"/tmp/sample-{pid}-{time.monotonic():.0f}.txt"
    sh("sudo", "sample", str(pid), str(seconds), "-mayDie", "-file", f, timeout=120)
    text = sh("sudo", "cat", f)
    i = text.find("Sort by top of stack")
    say(f"stack {name}", text[i:i + 2600] if i >= 0 else text[-600:])


def run(name, cmd, env, sample_at, timeout):
    say(name, "start " + " ".join(map(str, cmd))[:200])
    started = time.monotonic()
    p = subprocess.Popen(list(map(str, cmd)), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                         errors="replace", env={**os.environ, **env})

    def read():
        last = 0.0
        for line in p.stdout:
            now = time.monotonic()
            if "done=" not in line or now - last > 5 or "done=0 " in line or "done=100 " in line:
                say(name, line)
                last = now
    t = threading.Thread(target=read, daemon=True)
    t.start()
    for at in sample_at:
        while time.monotonic() - started < at and p.poll() is None:
            time.sleep(0.5)
        if p.poll() is None:
            top()
            stacks(p.pid, name)
    try:
        p.wait(max(1, timeout - (time.monotonic() - started)))
    except subprocess.TimeoutExpired:
        p.kill()
        say(name, "KILLED at the time limit")
    t.join(5)
    say(name, f"end after {time.monotonic() - started:.1f} s, exit {p.returncode}")


def bench():
    data, models, work = map(Path, sys.argv[2:5])
    work.mkdir(parents=True, exist_ok=True)
    root = Path(__file__).resolve().parents[2]
    sys.path.insert(0, str(root / "eval/pipeline"))
    from check import join_clips
    man = data / "fleurs/fleurs-test-3.json"
    recs = [r for r in json.loads(man.read_text())["records"] if r["language"] == "ja"][:3]
    join_clips(recs, man.parent, work / "ja.wav")
    for key in ("hw.ncpu", "hw.memsize", "machdep.cpu.brand_string", "hw.optional.arm.FEAT_DotProd",
                "hw.optional.arm.FEAT_I8MM", "kern.hv_vmm_present"):
        say("sysctl", sh("sysctl", key))
    top()
    cpu = {"MOJIROKU_WHISPER_CPU_ONLY": "1", "MOJIROKU_LLM_GPU_LAYERS": "0"}
    cli = root / "target/release/examples/transcribe_diarize_cli"
    run("cli", [cli, work / "ja.wav", models, "ja", work / "o.json", "--summary-prompt", work / "prompt.txt"],
        cpu, (6, 25, 80), 400)
    llm = root / "target/release/bundle/macos/mojiroku.app/Contents/MacOS/mojiroku-llm"
    gguf = next(iter(models.glob("qwen2.5-0.5b*.gguf")), None)
    if gguf and (work / "prompt.txt").exists():
        run("llm", [llm, gguf, work / "prompt.txt", "256", "--lang", "ja"], cpu, (6, 30), 240)


def watch():
    log = Path(sys.argv[2])
    seen, n, marks = 0, 0, [50, 90, 150, 260, 420, 600]
    while True:
        time.sleep(1)
        n += 1
        if log.exists():
            text = log.read_bytes()
            if len(text) > seen:
                say("app.log", text[seen:].decode("utf-8", "replace"))
                seen = len(text)
        if n % 20 == 0:
            top()
        if marks and time.monotonic() - T0 > marks[0]:
            marks.pop(0)
            for name in ("mojiroku", "mojiroku-stt", "mojiroku-llm"):
                for pid in sh("pgrep", "-x", name).split():
                    if pid.isdigit():
                        stacks(pid, name, 3)


{"bench": bench, "watch": watch}[sys.argv[1]]()
