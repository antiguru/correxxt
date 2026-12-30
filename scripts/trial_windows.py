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
both = (("ours", rexx), ("theirs", oorexx))
for name in names:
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
    for line in list(difflib.unified_diff(*outs, "ours", "theirs", lineterm="", n=0))[2:700]:
        print("  " + line[:260])
    shutil.rmtree(d, ignore_errors=True)
