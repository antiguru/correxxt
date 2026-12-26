"""Trial: who keeps a program's output open after its end, on Windows. Not for main."""

from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare_engines as ce

WINDOWS = sys.platform == "win32"
EXE = ".exe" if WINDOWS else ""


def start(rexx, program, cwd, service, output=subprocess.PIPE, more=None):
    environment = dict(os.environ, REXX_API_DIR=str(service), **(more or {}))
    return subprocess.Popen(
        [str(rexx), str(program)],
        stdin=subprocess.DEVNULL,
        stdout=output,
        stderr=subprocess.STDOUT if output == subprocess.PIPE else output,
        cwd=cwd,
        env=environment,
    )


def watch(process):
    """A thread that reads to the end of the output, and what it finds."""
    began, seen = time.monotonic(), {}

    def read():
        seen["text"] = process.stdout.read()
        seen["eof"] = time.monotonic() - began

    thread = threading.Thread(target=read, daemon=True)
    thread.start()
    return began, seen, thread


def services():
    if not WINDOWS:
        return "not asked"
    ask = (
        "Get-CimInstance Win32_Process -Filter \"Name='rxapi.exe'\" | "
        "ForEach-Object { \"$($_.ProcessId) parent $($_.ParentProcessId) $($_.ExecutablePath)\" }"
    )
    return subprocess.run(
        ["powershell", "-NoProfile", "-Command", ask], capture_output=True, text=True
    ).stdout.strip()


def single(title, rexx, source, work, stop, output=True):
    """Runs one small program, and says when it ends and when its output does."""
    place = Path(tempfile.mkdtemp(dir=work))
    service = Path(tempfile.mkdtemp(dir=work))
    program = work / "small.rex"
    program.write_text(source)
    process = start(rexx, program, place, service, subprocess.PIPE if output else subprocess.DEVNULL)
    if output:
        began, seen, thread = watch(process)
    else:
        began, seen, thread = time.monotonic(), {}, None
    process.wait(60)
    ended = time.monotonic() - began
    if thread:
        thread.join(20)
    eof = f"output ended at {seen['eof']:.2f} s" if "eof" in seen else "output OPEN after 20 s more"
    print(f"{title}: program ended at {ended:.2f} s, {eof if output else 'output not a pipe'}", flush=True)
    os.chdir(work)
    shutil.rmtree(place, ignore_errors=True)
    print(f"    its directory can be removed: {not place.exists()}")
    print("    services: " + (services().replace("\n", "; ") or "none"))
    if thread and "eof" not in seen or place.exists():
        stop(service)
        if thread:
            thread.join(10)
        shutil.rmtree(place, ignore_errors=True)
        print(
            f"    after the service was stopped: output {'ended' if not thread or 'eof' in seen else 'OPEN'},"
            f" directory removed: {not place.exists()}",
            flush=True,
        )


def corpus_round(rexx, work, held, names, jobs=4, limit=30):
    """Every program once on correxxt. Lists those whose output is open after their end."""
    service = Path(tempfile.mkdtemp(dir=work))
    holder = None
    if held:
        keeper = work / "keeper.rex"
        keeper.write_text("call RxQueue 'Create', 'KEEPER'\n")
        start(rexx, keeper, work, service, subprocess.DEVNULL).wait(30)
        holder = service
    late = []

    def one(name):
        place = Path(tempfile.mkdtemp(dir=work))
        fixtures, stdin, pairs = ce.sidecar(name)
        if fixtures:
            shutil.copytree(fixtures, place, dirs_exist_ok=True)
        more = {key: value for key, value in pairs if key not in ("CWD", "LD_LIBRARY_PATH")}
        process = start(rexx, ce.CORPUS / name, place, service, more=more)
        began, seen, thread = watch(process)
        try:
            process.wait(limit)
            ended = time.monotonic() - began
        except subprocess.TimeoutExpired:
            process.kill()
            late.append((name, "the program itself runs on"))
            return
        thread.join(3)
        if "eof" not in seen:
            thread.join(limit)
            eof = f"{seen['eof']:.1f} s" if "eof" in seen else f"not within {limit} s more"
            late.append((name, f"ended at {ended:.1f} s, output ended {eof}"))

    began = time.monotonic()
    with ThreadPoolExecutor(jobs) as pool:
        list(pool.map(one, names))
    print(f"  round of {len(names)} programs in {time.monotonic() - began:.0f} s: {len(late)} late")
    for name, what in late:
        print(f"    {name}: {what}", flush=True)
    if holder:
        stop_ours(rexx, holder)


def stop_ours(rexx, service):
    subprocess.run(
        [str(rexx.with_name("rxapi" + EXE)), "--stop"],
        env=dict(os.environ, REXX_API_DIR=str(service)),
        timeout=30,
        check=False,
    )


def stop_theirs(_service):
    subprocess.run(["taskkill", "/F", "/IM", "rxapi.exe"], capture_output=True, check=False)


KNOWN = ("targets_mid_command", "raises_part_line")


def describe(process, name):
    """Where a correxxt that does not end is."""
    lines = [f"--- {name}: process {process.pid} is still there"]
    ask = (
        f"Get-CimInstance Win32_Process -Filter 'ParentProcessId={process.pid}' | "
        "ForEach-Object { \"child $($_.ProcessId) $($_.CommandLine)\" }; "
        f"Get-Process -Id {process.pid} | Select-Object -ExpandProperty Threads | "
        "ForEach-Object { \"thread $($_.Id) $($_.ThreadState) $($_.WaitReason) $($_.TotalProcessorTime)\" }"
    )
    shown = subprocess.run(["powershell", "-NoProfile", "-Command", ask], capture_output=True, text=True)
    lines.append(shown.stdout + shown.stderr)
    cdb = Path(r"C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe")
    if cdb.exists():
        shown = subprocess.run(
            [str(cdb), "-pv", "-p", str(process.pid), "-y", r"target\release", "-c", "~*k 40; q"],
            capture_output=True, text=True, timeout=120, check=False,
        )
        lines.append(shown.stdout[-12000:])
    else:
        lines.append("no debugger here")
    print("\n".join(lines), flush=True)


def hunt(rexx, work, names, limit=20):
    """Runs programs of correxxt, and describes each that is still there after `limit` seconds."""
    service = Path(tempfile.mkdtemp(dir=work))
    keeper = work / "keeper.rex"
    keeper.write_text("call RxQueue 'Create', 'KEEPER'\n")
    start(rexx, keeper, work, service, subprocess.DEVNULL).wait(30)
    late, lock = [], threading.Lock()

    def one(name):
        place = Path(tempfile.mkdtemp(dir=work))
        fixtures, _, pairs = ce.sidecar(name)
        if fixtures:
            shutil.copytree(fixtures, place, dirs_exist_ok=True)
        more = {key: value for key, value in pairs if key not in ("CWD", "LD_LIBRARY_PATH")}
        process = start(rexx, ce.CORPUS / name, place, service, more=more)
        _, seen, _ = watch(process)
        try:
            process.wait(limit)
        except subprocess.TimeoutExpired:
            late.append(name)
            with lock:
                if not any(known in name for known in KNOWN) and len(late) < 12:
                    describe(process, name)
            process.kill()
        shutil.rmtree(place, ignore_errors=True)

    began = time.monotonic()
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(one, names))
    print(f"{len(names)} runs in {time.monotonic() - began:.0f} s, still there after {limit} s: {late}", flush=True)
    stop_ours(rexx, service)


def search(rexx):
    work = Path(tempfile.mkdtemp()).resolve()
    names = ce.programs("")
    print("== the program alone, 3000 times")
    hunt(rexx, work, ["lang/library_routine_method_directive_load.rex"] * 3000)
    libraries = [name for name in names if "library" in name or "native" in name]
    print(f"== {len(libraries)} programs with libraries, 6 times")
    hunt(rexx, work, libraries * 6)
    for _ in range(5):
        print("== the corpus")
        hunt(rexx, work, names)


def main():
    if sys.argv[1] == "--search":
        search(Path(sys.argv[2]).resolve())
        return
    ours, theirs, rounds = Path(sys.argv[1]).resolve(), sys.argv[2], int(sys.argv[3])
    work = Path(tempfile.mkdtemp()).resolve()
    engines = [("correxxt", ours, lambda service: stop_ours(ours, service))]
    if theirs != "-":
        engines.append(("ooRexx", Path(theirs).resolve(), stop_theirs))
    sleeping = "'exit 0'\ncall SysSleep 15\n"
    for name, rexx, stop in engines:
        print(f"== {name}")
        single("say", rexx, "say 'one'\n", work, stop)
        single("queue left behind", rexx, "call RxQueue 'Create', 'LEFT'\nsay 'one'\n", work, stop)
        single("the same, no pipe", rexx, "call RxQueue 'Create', 'LEFT'\nsay 'one'\n", work, stop, False)
        single("command", rexx, "'exit 0'\nsay 'one'\n", work, stop)
        single("redirected command", rexx, "address '' 'echo foo' with output using (.array~new)\nsay 'one'\n", work, stop)
        # A second program that uses the service while the first, which started it, ends.
        service = Path(tempfile.mkdtemp(dir=work))
        first, second = work / "first.rex", work / "second.rex"
        first.write_text("'exit 0'\ncall SysSleep 3\nsay 'one'\n")
        second.write_text(sleeping)
        process = start(rexx, first, work, service)
        began, seen, thread = watch(process)
        time.sleep(1.5)
        other = start(rexx, second, work, service, subprocess.DEVNULL)
        process.wait(30)
        ended = time.monotonic() - began
        thread.join(40)
        eof = f"{seen['eof']:.1f} s" if "eof" in seen else "not at all"
        print(f"beside another program: ended at {ended:.1f} s, output ended {eof}", flush=True)
        other.wait(60)
        print(f"    the other program ended at {time.monotonic() - began:.1f} s")
        stop(service)
    names = ce.programs("")
    for held in (False, True):
        print(f"== corpus on correxxt, service {'started before' if held else 'started by the programs'}")
        for _ in range(rounds):
            corpus_round(ours, work, held, names)
    for name in ("lang/context_rs_command.rex", "lang/command_redirected_off_baton.rex"):
        print(f"== {name} alone, 60 times")
        corpus_round(ours, work, False, [name] * 60)


if __name__ == "__main__":
    main()
