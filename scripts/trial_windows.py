#!/usr/bin/env python3
"""Trial: whole differences of chosen corpus programs, and small probes, on both interpreters."""
import difflib, os, subprocess, sys, tempfile, threading, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
import compare_engines as ce

rexx, oorexx, libs, probes = (Path(p).resolve() for p in sys.argv[1:5])
names = sys.argv[5:]
work = Path(tempfile.mkdtemp()).resolve()
for w in ("ours", "theirs"):
    (work / f"{w}-service").mkdir()
lib = work / "libraries"; lib.mkdir()
import shutil
for f in libs.iterdir():
    if f.is_file() and not ce.INTERPRETER.fullmatch(f.name):
        shutil.copy(f, lib)
both = tuple(x for x in (("ours", rexx), ("theirs", oorexx)) if x[1].is_file())
for name in names if len(both) == 2 else []:
    print(f"##### {name}", flush=True)
    outs = []
    for which, exe in both:
        d = work / "run"
        try:
            a = ce.run(exe, name, d, work / f"{which}-service", lib, 40)
        except ce.InUse:
            a = None
        if a is None:
            outs.append(["(no end)"]); continue
        text = a[0].replace(str(d).encode(), b"<dir>").replace(str(ce.CORPUS).encode(), b"<corpus>")
        lines = text.decode("utf-8", "backslashreplace").splitlines()
        outs.append(lines + [f"status {a[1]}", f"codes {a[2]}"])
    for line in list(difflib.unified_diff(*outs, "ours", "theirs", lineterm="", n=0))[2:160]:
        print("  " + line[:260])
    shutil.rmtree(d, ignore_errors=True)
for p in sorted(probes.glob("*.rex")):
    for which, exe in both:
        d = work / f"p{which}{p.stem}"; d.mkdir()
        shutil.copy(p, d)
        env = dict(os.environ, REXX_API_DIR=str(work / f"{which}-service"))
        print(f"===== {p.stem} {which}", flush=True)
        try:
            r = subprocess.run([str(exe), p.name], cwd=d, env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=40)
            print(r.stdout.decode("utf-8", "backslashreplace").replace("\r", "") + r.stderr.decode("utf-8", "backslashreplace")[:1500].replace("\r", ""), "status", r.returncode, flush=True)
        except subprocess.TimeoutExpired as e:
            print("(no end)", e.stdout, flush=True)

import _winapi, ctypes
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
def connected(h):
    """Waits for a client that stays: a program may open the pipe only to look at it."""
    while True:
        try:
            _winapi.ConnectNamedPipe(h, 0)
        except OSError:
            pass
        time.sleep(0.3)
        try:
            _winapi.PeekNamedPipe(h)
            return
        except OSError:
            k32.DisconnectNamedPipe(ctypes.c_void_p(h))
def pipe_case(label, source, script, stdin=False):
    """Runs source with a pipe named by PIPE (or as stdin) that `script` feeds: a list of (seconds, bytes or None to close)."""
    for which, exe in both:
        d = work / f"pipe-{label}-{which}"; d.mkdir()
        (d / "p.rex").write_text(source)
        name = r"\\.\pipe\probe-" + label + which
        env = dict(os.environ, PIPE=name, REXX_API_DIR=str(work / f"{which}-service"))
        if not stdin:
            h = _winapi.CreateNamedPipe(name, _winapi.PIPE_ACCESS_DUPLEX, 0, 1, 4096, 4096, 0, 0)
        p = subprocess.Popen([str(exe), "p.rex"], cwd=d, env=env, stdin=subprocess.PIPE if stdin else subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        def feed():
            try:
                if not stdin:
                    connected(h)
                for wait, data in script:
                    time.sleep(wait)
                    if data is None:
                        p.stdin.close() if stdin else _winapi.CloseHandle(h)
                    elif stdin:
                        p.stdin.write(data); p.stdin.flush()
                    else:
                        _winapi.WriteFile(h, data)
            except OSError as e:
                print("feeder", e)
        t = threading.Thread(target=feed, daemon=True); t.start()
        out = []
        r = threading.Thread(target=lambda: out.append(p.stdout.read()), daemon=True); r.start()
        try:
            p.wait(20); r.join(5)
            print(f"===== pipe {label} {which}:", b"".join(out).decode("utf-8", "backslashreplace").replace("\r", ""), "status", p.returncode, flush=True)
        except subprocess.TimeoutExpired:
            p.kill(); r.join(5)
            print(f"===== pipe {label} {which}: (no end)", b"".join(out), flush=True)

