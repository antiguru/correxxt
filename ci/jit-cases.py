"""Runs the JIT's cases (`src/correxxt/src/ir/drive/jit_cases`) through a `rexx` binary.

Usage: jit-cases.py REXX CASE_FILE...

Each case's program runs as `t.rex` in a directory of its own. Its stdout followed by its stderr,
with the program's full path read as `t.rex`, must be the case's expected output without the lines
that say which loops compiled and whether builtin calls took the quiet path: only the in-process
test can see those. A platform where the
library tests do not build (Windows) runs the cases this way, with a `rexx` built with the `jit`
feature, so that the code Cranelift generates there runs on every case.
"""

import os
import subprocess
import sys
import tempfile

REPORT_LINES = ("compiled: ", "quiet builtin calls: ", "quiet compound accesses: ")


def cases(path):
    """Yields (line, program, expected) for each `run` case of a case file."""
    with open(path, encoding="utf-8") as f:
        lines = f.read().split("\n")
    i = 0
    while i < len(lines):
        if lines[i] != "run":
            i += 1
            continue
        start = i + 1
        end = lines.index("----", start)
        program = "\n".join(lines[start:end]) + "\n"
        out_end = end + 1
        while out_end < len(lines) and lines[out_end] != "":
            out_end += 1
        expected = [
            line for line in lines[end + 1 : out_end] if not line.startswith(REPORT_LINES)
        ]
        yield start, program, "".join(line + "\n" for line in expected)
        i = out_end


def main():
    rexx = os.path.abspath(sys.argv[1])
    failures = 0
    count = 0
    for path in sys.argv[2:]:
        for line, program, expected in cases(path):
            count += 1
            with tempfile.TemporaryDirectory() as directory:
                program_path = os.path.join(directory, "t.rex")
                with open(program_path, "w", encoding="utf-8", newline="\n") as f:
                    f.write(program)
                ran = subprocess.run(
                    [rexx, "t.rex"],
                    cwd=directory,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    timeout=120,
                )
                actual = (ran.stdout + ran.stderr).decode("utf-8", "replace")
                actual = actual.replace("\r\n", "\n")
                for root in {directory, os.path.realpath(directory)}:
                    actual = actual.replace(os.path.join(root, "t.rex"), "t.rex")
            if actual != expected:
                failures += 1
                print(f"{path}:{line}: output differs (exit {ran.returncode})")
                print("  expected: " + repr(expected))
                print("  actual:   " + repr(actual))
    print(f"{count - failures} of {count} cases match")
    return 1 if failures or count == 0 else 0


if __name__ == "__main__":
    sys.exit(main())
