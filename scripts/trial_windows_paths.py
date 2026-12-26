"""Trial: how ooRexx on Windows divides paths, and the status it ends with. Not for main."""

from pathlib import Path
import subprocess
import sys
import tempfile

PATHS = r"""
parse arg which
names = .array~of('C:\a\b.txt:s', 'C:/a/b.txt:s:$DATA', 'a\b:c', 'a/b:c', 'a:b:c', 'b.txt:s', ':', ':b', ':\b', 'C::b', 'C:\a.b\', 'a.b/', -
  '\\?\UNC\server\share\f.txt', '//?/C:/a/b.txt', '\\server', '\\server\', '\\server\share\', '\\', '//', 'C:\\', 'C:\\a', 'a\\', 'a//b//', '..\', './', -
  'C:..', 'C:.', 'C:\..\a', '\\server\share\..\..\f', 'C:\a\...', '...', '.a.b', 'a..b', 'a.', '.', 'a b\c d.e f', 'COM1', 'nul.txt', 'C:\a\NUL', 'z:b', 'Z:\q', 'C:\a\ ', 'C:\ a')
if which == 'drive' then names = .array~of('C:b.txt', 'C:', 'D:b.txt', '\a\b', 'b')
say 'cwd' directory()
do name over names
  say 'FS' || '9'x || name || '9'x || f('D', name) || '9'x || f('P', name) || '9'x || f('N', name) || '9'x || f('L', name) || '9'x || f('E', name)
  say 'FI' || '9'x || name || '9'x || m('name', name) || '9'x || m('parent', name) || '9'x || m('path', name) || '9'x || m('absolutePath', name) || '9'x || m('extension', name) || '9'x || m('string', name)
  say 'QU' || '9'x || name || '9'x || q(name)
end
if which == 'drive' then exit
do pair over .array~of(.array~of('f', 'c:/p'), .array~of('/f', 'c:\p\'), .array~of('C:\f', 'c:\p'), .array~of('f', 'C:'), .array~of('f', 'C:\'))
  say 'F2' || '9'x || pair[1] || '9'x || pair[2] || '9'x || .File~new(pair[1], pair[2])~path || '9'x || .File~new(pair[1], pair[2])~absolutePath
end
say 'CO' || '9'x || .File~separator || '9'x || .File~pathSeparator || '9'x || .RexxInfo~directorySeparator || '9'x || .RexxInfo~pathSeparator
say 'EQ' || '9'x || (.File~new('C:/a/B.txt') = .File~new('c:\A\b.TXT')) || '9'x || .File~new('C:/a/B.txt')~compareTo(.File~new('c:\A\b.TXT')) || '9'x || .File~isCaseSensitive
do root over .File~listRoots
  say 'LR' || '9'x || root
end
exit
f: signal on syntax name failed
  return '['filespec(arg(1), arg(2))']'
m: signal on syntax name failed
  return '['.File~new(arg(2))~send(arg(1))']'
q: signal on syntax name failed
  return '['qualify(arg(1))']'
failed: return 'Error' condition('o')~code
"""

STATUSES = ["300", "-1", "4294967295", "4294967296", "2147483647", "2147483648", "-2147483648", "-2147483649",
            "32767", "32768", "-32768", "-32769", "65536", "255", "256", "1.0", "3E2", "1.5", "'abc'", "''", "' 7 '", ""]


def run(command, cwd):
    done = subprocess.run(command, capture_output=True, check=False, cwd=cwd, timeout=60, stdin=subprocess.DEVNULL)
    return done.returncode, (done.stdout + done.stderr).decode("cp1252", "replace")


def main():
    rexx = str(Path(sys.argv[1]).resolve())
    print(run([rexx, "-v"], None)[1])
    with tempfile.TemporaryDirectory() as directory:
        directory = Path(directory).resolve()
        program = directory / "paths.rex"
        program.write_text(PATHS)
        inner = directory / "one" / "two"
        inner.mkdir(parents=True)
        for which, cwd in (("all", inner), ("drive", Path.cwd())):
            status, text = run([rexx, str(program), which], cwd)
            print(f"== {which}, status {status}\n{text}")
        print("== statuses: the process, %errorlevel% in a batch file, RC of ADDRESS SYSTEM")
        batch = directory / "status.bat"
        batch.write_text(f'@"{rexx}" %1 >nul 2>&1\n@echo %errorlevel%\n')
        asks = directory / "asks.rex"
        asks.write_text("parse arg command\naddress system command with output stem o. error stem e.\nsay 'RC' rc\n")
        programs = [(f"exit {value}".strip(), f"exit {value}\n") for value in STATUSES]
        programs += [("return 300", "return 300\n"), ("Error 90 raised", "raise syntax 90.900\n"), ("Error 42", "say 1/0\n"),
                     ("translation error 35", "say 1 +\n"), ("no such program", None)]
        for index, (shown, text) in enumerate(programs):
            path = directory / f"status{index}.rex"
            if text is not None:
                path.write_text(text)
            ours, _ = run([rexx, str(path)], directory)
            level = run(["cmd", "/c", str(batch), str(path)], directory)[1].split() if sys.platform == "win32" else ["-"]
            code = run([rexx, str(asks), f'"{rexx}" "{path}"' if sys.platform != "win32" else f"{rexx} {path}"], directory)[1].strip()
            print(f"ST\t{shown}\t{ours}\t{level[-1]}\t{code}")


main()
