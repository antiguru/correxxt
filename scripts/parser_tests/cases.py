#!/usr/bin/env python3
"""Run the longer programs of corpus/parser/*.cases, with their output, errors and trace.

usage: cases.py REXX [FILE.cases ...]

A case is a block of lines:

  %%% case NAME
  %%% about ...           what it shows, and the rules of the specification that it rests on
  %%% program FLAGS       The program follows, up to the next line with %%%. With the flag `raw`, %XX
                          stands for a byte, and the only line ends are those written as %0A or %0D.
                          With `noeol` there is none after the last line.
  %%% rejected CODE line LINE
                          No clause runs, since the program can't be read or its directives can't be
                          installed. The exit status belongs to the error.
  %%% shows TEXT          the clause that the report of this error shows
  %%% runs STATUS         The program runs and ends with this exit status. Its output follows.
  %%% nolineend           The output ends without a line end.
  %%% errors              The error output follows. Error messages are cut after their numbers.
  %%% trace               The error output with `::options trace i` as the last line of the program.

Programs are data, with the bytes 80 to FF as they are, so a .cases file is read as Latin-1.
Run this under a memory cap (docs/developing.md).
"""

from concurrent.futures import ThreadPoolExecutor
from itertools import zip_longest
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from check import CHECKSUMS, limit_memory

SECONDS = 60
WITH_LINES = ("program", "runs", "errors", "trace")
TRACE_ON = b"::options trace i\n"
# Can the program be read? A program that fails in its first clause looks like one that can't.
READS = """\
parse arg file
signal on syntax
routine = .routine~newFile(file)
exit 0
syntax: exit 1
"""

# The wording of a message may change, and so may what the trace says of a routine that starts.
MESSAGE = re.compile(
    rb"^(Error \d+ running .* line \d+:|Error \d+(?:\.\d+)?(?: running [^:]*)?:).*$", re.M
)
ROUTINE = re.compile(rb"^( +(?:>I>|<I<)).*$", re.M)
# The line of a report that names a routine or method that isn't written in Rexx.
NATIVE = re.compile(rb'^ +\*-\* [^\n]*"[^\n]*"[^\n]*\.\n', re.M)
REFUSED = re.compile(
    rb"\A((?: *\d+ \*-\* .*\n)?)Error (\d+) running p\.rex line (\d+):\nError (\d+\.\d+):\n\Z"
)


def readable(text):
    return "".join(chr(b) if 32 <= b < 127 and b != 37 or b == 10 else f"%{b:02X}" for b in text)


def lines(text):
    return readable(text).rstrip("\n").split("\n")


def load(path):
    """The cases of a file: dictionaries with the words after each %%% line, and lists of lines."""
    cases = []
    for line in path.read_text(encoding="latin-1").removesuffix("\n").split("\n"):
        if line.startswith("%%% "):
            part, _, rest = line[4:].partition(" ")
            if part == "case":
                cases.append({})
            cases[-1][part] = [rest] if part in WITH_LINES else rest
        else:
            cases[-1][part].append(line)
    return cases


def program_of(case):
    flags, *text = case["program"]
    if "raw" in flags:
        text = "".join(text).encode("latin-1")
        return re.sub(rb"%([0-9A-F]{2})", lambda byte: bytes([int(byte[1], 16)]), text)
    return "\n".join(text).encode("latin-1") + (b"" if "noeol" in flags else b"\n")


def execute(rexx, directory, *arguments):
    return subprocess.run(
        [rexx, *arguments],
        capture_output=True,
        cwd=directory,
        env=dict(os.environ, REXX_API_DIR=directory, XDG_RUNTIME_DIR=directory),
        stdin=subprocess.DEVNULL,
        timeout=SECONDS,
        preexec_fn=limit_memory,
    )


def outcome(rexx, program):
    """How the program ends, as the lines of a case, and its error output."""
    with tempfile.TemporaryDirectory(prefix="parser-tests-") as directory:
        directory = str(Path(directory).resolve())
        path = Path(directory, "p.rex")
        path.write_bytes(program)
        try:
            result = execute(rexx, directory, path)
        except subprocess.TimeoutExpired:
            return [f"%%% no end within {SECONDS} seconds"], []
        output, errors = (
            text.replace(directory.encode() + b"/", b"") for text in (result.stdout, result.stderr)
        )
        errors = NATIVE.sub(b"", ROUTINE.sub(rb"\1", MESSAGE.sub(rb"\1", errors)))
        refused = REFUSED.match(errors)
        if refused and not output and result.returncode == 256 - int(refused[2]):
            Path(directory, "reads.rex").write_text(READS, encoding="ascii")
            if execute(rexx, directory, "reads.rex", path).returncode == 1:
                found = [f"%%% rejected {refused[4].decode()} line {refused[3].decode()}"]
                if refused[1]:
                    clause = refused[1].rstrip(b"\n").partition(b"*-* ")[2]
                    found.append(f"%%% shows {readable(clause)}")
                return found, lines(errors)
    found = [f"%%% runs {result.returncode}"]
    if output:
        found += lines(output) if output.endswith(b"\n") else [*lines(output), "%%% nolineend"]
    if errors:
        found += ["%%% errors", *lines(errors)]
    return found, lines(errors)


def stated(case):
    """How the case says that the program ends, in the form of `outcome`."""
    if "rejected" in case:
        shows = [f"%%% shows {case['shows']}"] if "shows" in case else []
        return [f"%%% rejected {case['rejected']}", *shows]
    status, *output = case["runs"]
    result = [f"%%% runs {status}", *output]
    if "nolineend" in case:
        result.append("%%% nolineend")
    if "errors" in case:
        result += ["%%% errors", *case["errors"][1:]]
    return result


def failure(rexx, case):
    """What the interpreter does otherwise than the case says, or None."""
    program = program_of(case)
    pairs = [("", stated(case), outcome(rexx, program)[0])]
    if "trace" in case:
        traced = outcome(rexx, program.rstrip(b"\n") + b"\n" + TRACE_ON)[1]
        pairs.append(("trace, ", case["trace"][1:], traced))
    for part, wanted, found in pairs:
        for number, (old, new) in enumerate(zip_longest(wanted, found, fillvalue="(end)"), 1):
            if old != new:
                return f"{part}line {number}:\n    expected: {old}\n    got:      {new}"
    return None


def main():
    if len(sys.argv) < 2 or sys.argv[1].startswith("-"):
        sys.exit(__doc__)
    rexx = Path(sys.argv[1]).resolve()
    files = [Path(name) for name in sys.argv[2:]] or sorted(CHECKSUMS.parent.glob("*.cases"))
    failed = 0
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        for path in files:
            cases = load(path)
            results = list(pool.map(lambda case: failure(rexx, case), cases))
            for case, result in zip(cases, results):
                if result:
                    print(f"{path.name}, {case['case']}, {result}")
            passed = results.count(None)
            failed += len(cases) - passed
            print(f"{path.name}: {passed} of {len(cases)} pass", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
