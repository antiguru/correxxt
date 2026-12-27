#!/usr/bin/env python3
"""Run the differential corpus on correxxt and on ooRexx and list the programs that differ.

usage: compare_engines.py REXX OOREXX LIBRARIES [--jobs N] [--timeout SECONDS] [--only TEXT]
                          [--windows] [--expected FILE]

REXX and OOREXX are the paths of the two `rexx` commands, each with its library where it finds it.
The programs are those of `corpus/differential.txt`, which `tests/corpus.rs` runs on Linux. This
script needs neither Cargo nor the test harness, so it runs where that one does not build. It runs
each program on both interpreters in the same fresh directory, with the fixtures, the standard
input and the environment that lie beside it.

Standard output and the exit status must be equal. Of standard error it compares the error codes,
because the specification leaves the texts open. A program that ends in time on neither side is no
answer and is listed as such.

LIBRARIES is the directory of the native libraries that some programs load. ooRexx's build makes them
beside its own. A program's `.env` names the directory as `{oraclelib}`, and gets a copy of it without
the interpreter's own libraries: macOS prefers what the search path holds even where a program gives
a full path, so correxxt would load ooRexx's.

`--windows` puts aside a difference that every program there would show: ooRexx's exit status of an
error is negative, and it is compared as the low byte that a status has elsewhere. Both write a
carriage return and a line feed at the end of a line there, so line ends are compared as they are.

FILE names programs that may differ, one a line, with the reason after a tab. The exit status is 1
when another program differs, or when one that FILE names does not, unless its reason starts with
`at times:`.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

CORPUS = Path(__file__).resolve().parents[1] / "corpus"
LIBRARY_PATH = {"win32": "PATH", "darwin": "DYLD_LIBRARY_PATH"}
INTERPRETER = re.compile(r"(lib)?rexx(api)?\W.*")
CODE = re.compile(rb"^Error (\d+(?:\.\d+)?)", re.MULTILINE)


def programs(only):
    """The programs of the differential, as paths relative to the corpus."""
    lines = (CORPUS / "differential.txt").read_text(encoding="utf-8").splitlines()
    names = [line for line in lines if line and not line.startswith("#")]
    return [name for name in names if only in name]


def sidecar(program):
    """The fixtures, the standard input and the environment beside a program."""
    stem = CORPUS / program.removesuffix(".rex")
    fixtures = stem.with_name(stem.name + ".d")
    stdin = stem.with_name(stem.name + ".stdin")
    settings = stem.with_name(stem.name + ".env")
    pairs = []
    if settings.is_file():
        for line in settings.read_text(encoding="utf-8").splitlines():
            if line.strip() and not line.startswith("#"):
                pairs.append(line.strip().split("=", 1))
    return fixtures if fixtures.is_dir() else None, stdin if stdin.is_file() else None, pairs


def remove(directory):
    """Removes a directory. Windows refuses while a process that the program left still uses it."""
    for _ in range(50):
        shutil.rmtree(directory, ignore_errors=True)
        if not directory.exists():
            return
        time.sleep(0.1)
    raise InUse


class InUse(Exception):
    """A program's directory is still in use after its end."""


def run(rexx, program, directory, service, libraries, timeout):
    """What one interpreter answers: its output, its exit status and its error codes."""
    fixtures, stdin, pairs = sidecar(program)
    remove(directory)
    if fixtures:
        shutil.copytree(fixtures, directory)
    else:
        directory.mkdir()
    environment = dict(os.environ, REXX_API_DIR=str(service), XDG_RUNTIME_DIR=str(service))
    cwd = directory
    for name, value in pairs:
        value = value.replace("{run}", str(directory)).replace("{oraclelib}", str(libraries))
        if name == "CWD":
            cwd = directory / value
            cwd.mkdir(parents=True, exist_ok=True)
        elif name == "LD_LIBRARY_PATH":
            ours = LIBRARY_PATH.get(sys.platform, name)
            environment[ours] = os.pathsep.join(filter(None, (value, os.environ.get(ours))))
        else:
            environment[name] = value
    with open(stdin or os.devnull, "rb") as given:
        try:
            ended = subprocess.run(
                [str(rexx), str(CORPUS / program)],
                stdin=given,
                capture_output=True,
                cwd=cwd,
                env=environment,
                timeout=timeout,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return None
    return ended.stdout, ended.returncode & 0xFFFFFFFF, CODE.findall(ended.stderr), ended.stderr


def first_difference(ours, theirs, directory):
    """The first line that differs, on both sides, with the program's directory as `<dir>`."""
    places = [(str(directory).encode(), b"<dir>"), (str(CORPUS).encode(), b"<corpus>")]
    for place, name in places:
        ours, theirs = ours.replace(place, name), theirs.replace(place, name)
    left, right = ours.splitlines(), theirs.splitlines()
    for at in range(max(len(left), len(right))):
        pair = [side[at] if at < len(side) else b"(no line)" for side in (left, right)]
        if pair[0] != pair[1]:
            shown = [line.decode("utf-8", "backslashreplace")[:200] for line in pair]
            return f"line {at + 1}: correxxt {shown[0]!r}, ooRexx {shown[1]!r}"
    def ends(text):
        return [text[i - 12 : i + 2] for i in range(len(text)) if text[i : i + 1] == b"\n"][:6]
    return f"line ends: correxxt {ends(ours)!r}, ooRexx {ends(theirs)!r}"


def compare(program, options, work):
    """The difference between the two answers in one line, or None."""
    name = re.sub(r"\W", "_", program)
    directory = work / name
    answers = []
    for which, rexx in (("ours", options.rexx), ("theirs", options.oorexx)):
        service = work / f"{which}-service"
        libraries, timeout = options.libraries, options.timeout
        try:
            answers.append(run(rexx, program, directory, service, libraries, timeout))
        except InUse:
            return "correxxt left a process that uses the program's directory"
    shutil.rmtree(directory, ignore_errors=True)
    if options.windows:
        answers = [
            answer and (answer[0], answer[1] & 0xFF, *answer[2:])
            for answer in answers
        ]
    ours, theirs = answers
    if ours is None or theirs is None:
        late = [name for name, answer in (("correxxt", ours), ("ooRexx", theirs)) if answer is None]
        return f"no end in {options.timeout} s: {', '.join(late)}"
    said = "".join(
        f"; {name} says {(answer[3].splitlines() or [b''])[-1].decode('utf-8', 'backslashreplace')[:150]!r}"
        for name, answer in (("correxxt", ours), ("ooRexx", theirs))
        if answer[3] and ours[2] != theirs[2]
    )
    if ours[0] != theirs[0]:
        return "output, " + first_difference(ours[0], theirs[0], directory) + said
    if ours[1] != theirs[1]:
        return f"exit status: correxxt {ours[1]}, ooRexx {theirs[1]}{said}"
    if ours[2] != theirs[2]:
        shown = [b" ".join(codes).decode() for codes in (ours[2], theirs[2])]
        return f"error codes: correxxt {shown[0]}, ooRexx {shown[1]}"
    return None


def expected(path):
    """The programs that may differ."""
    if path is None:
        return {}
    rows = {}
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            name, _, reason = line.partition("\t")
            rows[name] = reason
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("rexx", type=lambda path: Path(path).resolve())
    parser.add_argument("oorexx", type=lambda path: Path(path).resolve())
    parser.add_argument("libraries", type=lambda path: Path(path).resolve())
    parser.add_argument("--jobs", type=int, default=os.cpu_count())
    parser.add_argument("--timeout", type=float, default=60)
    parser.add_argument("--only", default="")
    parser.add_argument("--windows", action="store_true")
    parser.add_argument("--expected")
    options = parser.parse_args()
    names = programs(options.only)
    allowed = expected(options.expected)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        work = Path(work).resolve()
        for which in ("ours", "theirs"):
            (work / f"{which}-service").mkdir(mode=0o700)
        given, options.libraries = options.libraries, work / "libraries"
        options.libraries.mkdir()
        for library in given.iterdir():
            if library.is_file() and not INTERPRETER.fullmatch(library.name):
                shutil.copy(library, options.libraries)
        with ThreadPoolExecutor(options.jobs) as pool:
            answers = list(pool.map(lambda name: compare(name, options, work), names))
    differing = {name: answer for name, answer in zip(names, answers) if answer}
    for name, answer in differing.items():
        note = f" (expected: {allowed[name]})" if name in allowed else ""
        print(f"{name}\t{answer}{note}")
    gone = [
        name
        for name in names
        if name in allowed and name not in differing and not allowed[name].startswith("at times:")
    ]
    for name in gone:
        print(f"{name}\tno longer differs; take it out of {options.expected}")
    unexpected = [name for name in differing if name not in allowed]
    print(f"{len(names)} programs, {len(differing)} differ, {len(unexpected)} of them unexpected")
    return 1 if unexpected or gone else 0


if __name__ == "__main__":
    sys.exit(main())
