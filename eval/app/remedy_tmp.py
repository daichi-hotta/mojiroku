"""TEMPORARY (never merge): one short meeting per remedy in the real app."""
import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run as e2e  # noqa: E402

p = argparse.ArgumentParser()
for name in ("app", "axdrive", "audio", "work"):
    p.add_argument("--" + name, type=Path, required=True)
a = p.parse_args()
a.work.mkdir(parents=True)
e2e.DATA_DIR.mkdir(parents=True, exist_ok=True)
(e2e.DATA_DIR / "settings.json").write_text(json.dumps({"language": "ja", "transcribe_language": "ja"}))
first = True
for n in range(2):
    for remedy in ("now", "late", "keepold", "stopfirst", "toggle", "restart", "none"):
        work = a.work / f"{remedy}{n}"
        work.mkdir()
        run = e2e.Run(argparse.Namespace(app=a.app, axdrive=a.axdrive, work=work, row_timeout=60, part="meeting"))
        log = work / "app.log"
        run.app = subprocess.Popen([str(a.app)], stdout=log.open("wb"), stderr=subprocess.STDOUT,
                                   env={**os.environ, "MOJIROKU_NO_UPDATE_CHECK": "1", "DIAG_REMEDY": remedy})
        try:
            run.start_meeting(first=first)
            first = False
            earlier = run.recording_ids()
            time.sleep(1)
            run.play(a.audio, 30, pause=True)
            time.sleep(1)
            run.ax("press", e2e.STOP_AND_SAVE, 10)
            rid = run.wait_for_row(earlier)
            time.sleep(1)
            print(f"DIAG {remedy}: {run.system_track(rid)}", flush=True)
        except SystemExit:
            print(f"DIAG {remedy}: failed", flush=True)
        for line in log.read_text(errors="replace").splitlines():
            if "DIAGS" in line or "system audio" in line or "SCStream" in line:
                print("DIAG   ", line, flush=True)
        run.close()
