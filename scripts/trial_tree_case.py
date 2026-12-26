"""Trial: whether the wildcards of SysFileTree ignore case, on both engines on macOS. Not for main."""

from pathlib import Path
import platform
import subprocess
import sys
import tempfile

PROGRAM = """say 'caseSensitiveFiles' .RexxInfo~caseSensitiveFiles 'there:' .File~new('Sub')~list~sort~makeString('l', ' ')
do spec over .array~of('Sub/*.TXT', 'SUB/*.txt', 'Sub/?.TXT', 'Sub/?.txt', 'sub/*.*', 'SUB/*', 'Sub/B*', 'Sub/b*', 'SUB/B.TXT', 'Sub/c.txt', 'Sub/[bc].txt', 'Sub/[[:upper:]].TXT', 'Sub/[[:upper:]].txt', 'S?B', '*.TXT')
  do options over .array~of('F', 'FO', 'FI', 'FOI', 'FSO', 'FSOI', 'BO', 'BOI')
    drop s.
    rc = SysFileTree(spec, 's.', options)
    line = ''
    do i = 1 to s.0
      line = line || ' [' || s.i || ']'
    end
    say left(spec, 20) left(options, 5) rc s.0 || line
  end
end
"""


def main():
    print(platform.platform())
    results = []
    with tempfile.TemporaryDirectory() as directory:
        directory = Path(directory).resolve()
        (directory / "Sub").mkdir()
        (directory / "Sub" / "b.txt").write_text("x")
        (directory / "Sub" / "C.TXT").write_text("x")
        (directory / "top.txt").write_text("x")
        (directory / "tree.rex").write_text(PROGRAM)
        for engine, rexx in (("correxxt", sys.argv[1]), ("ooRexx r14327", sys.argv[2])):
            done = subprocess.run([str(Path(rexx).resolve()), "tree.rex"], capture_output=True, check=False, cwd=directory, timeout=60, stdin=subprocess.DEVNULL)
            lines = (done.stdout + done.stderr).decode("utf-8", "replace").replace(str(directory), "CWD").splitlines()
            results.append(lines)
            print(f"== {engine}, status {done.returncode}")
            print("\n".join(lines))
    print("== lines that differ")
    for ours, theirs in zip(*results):
        if ours != theirs:
            print("ours  ", ours)
            print("ooRexx", theirs)


main()
