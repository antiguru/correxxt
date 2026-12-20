"""Correctness smoke with the existing Correxxt parity process runner."""
import argparse
import importlib.util
import os
from pathlib import Path
import tempfile

HERE = Path(__file__).resolve().parent
p = argparse.ArgumentParser(description=__doc__)
for name in ("oracle", "candidate", "harness", "folder", "output"):
    p.add_argument(f"--{name}", type=Path, required=True)
p.add_argument("--forum-limit", type=int, default=32)
p.add_argument("--person-limit", type=int, default=20)
a = p.parse_args()
loader = importlib.util.spec_from_file_location("parity", a.harness.resolve())
runner = importlib.util.module_from_spec(loader)
loader.loader.exec_module(runner)
source = HERE.parent / "programs/forum-rank.rex"
folder = a.folder.absolute()
expected = (folder / "expected.txt").read_bytes()
for label, executable, variable in [
    ("oracle", a.oracle.resolve(), "XDG_RUNTIME_DIR"),
    ("candidate", a.candidate.resolve(), "REXX_API_DIR"),
]:
    run = (a.output / label).resolve()
    run.mkdir(parents=True)
    (run / "tmp").mkdir()
    env = {"LC_ALL": "C", "PATH": f"{executable.parent}:{os.defpath}", "REXX_HASH_SEED": "1",
           "LD_LIBRARY_PATH": f"{executable.parent}:{executable.parent.parent/'lib'}",
           "TMPDIR": str(run / "tmp")}
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="rexx-parity-") as api:
        env[variable] = api
        try:
            status, _, _ = runner.run_measured(
                executable, [source, str(a.forum_limit), str(a.person_limit), folder], run, env, 120
            )
        finally:
            runner.stop_api_daemons(api, variable)
    stdout = (run / "stdout").read_bytes()
    stderr = (run / "stderr").read_bytes()
    if status or stderr or stdout != expected:
        raise SystemExit(f"{label} mismatch: exit {status}; stderr {stderr!r}; see {run}")
    print(f"{label}: exact output matched SQLite ({len(stdout.splitlines())} lines)")
