"""Trial: file names outside ASCII, and `/` in a program's name, on both engines on Windows. Not for main."""

import ctypes
import os
from pathlib import Path
import subprocess
import sys
import tempfile

NAMES = r"""
parse arg given
say 'argument      ' c2x(given)
parse source . . file
say 'own name      ' c2x(filespec('n', translate(file, '/', '\')))
do kind over .array~of('FO', 'DO')
  call SysFileTree '*', 's.', kind
  names = .array~new
  do i = 1 to s.0
    names~append(substr(s.i, max(lastpos('\', s.i), lastpos('/', s.i)) + 1))
  end
  do name over names~sort
    if verify(name, xrange('20'x, '7e'x)) = 0 then do
      say 'plain' kind '['name']' 'exists' SysFileExists(name) 'line [' || linein(name) || ']' stream(name, 'c', 'close')
      iterate
    end
    if kind == 'FO' then say 'SysFileTree   ' c2x(name) 'read back [' || linein(name) || ']' SysFileExists(name) stream(name, 'c', 'close')
    else say 'SysFileTree D ' c2x(name)
  end
end
say 'all of .File~list' .File~new('.')~list~sort~makeString('l', ' ')
do name over .File~new('.')~list~sort
  if verify(name, xrange('20'x, '7e'x)) \= 0 then say '.File~list     ' c2x(name)
end
names. = ''
names.1 = 'UTF-8 u-umlaut ' ; names.1.1 = 'C3BC'x
names.2 = 'byte FC        ' ; names.2.1 = 'FC'x
names.3 = 'UTF-8 zhong    ' ; names.3.1 = 'E4B8AD'x
names.4 = 'UTF-8 euro     ' ; names.4.1 = 'E282AC'x
names.5 = 'byte 80        ' ; names.5.1 = '80'x
do i = 1 to 5
  name = names.i.1'.txt'
  say names.i 'exists' SysFileExists(name) (stream(name, 'c', 'query exists') \== '') -
    .File~new(name)~exists 'line [' || linein(name) || ']' stream(name, 's')
  call stream name, 'c', 'close'
  new = 'new'i'-'names.i.1
  say names.i 'write ' lineout(new, 'x') lineout(new) SysMkDir('dir'i'-'names.i.1)
end
say 'environment   ' c2x(value('TRIAL_NAME', , 'ENVIRONMENT'))
do i = 1 to 2
  out = .array~new
  address system 'type "'names.i.1'.txt"' with output using (out) error using (.array~new)
  say names.i 'type  ' rc out~items out[1]
end
"""

SIBLING = r"""
parse source . how file
say how 'as' file
say 'package' .context~package~name
call beside
say result
exit 0
"""

BARE = r"""
parse arg dir
do cut over .array~of('\', '/')
  any = dir || cut'any.rex'
  called = dir || cut'called.rex'
  call try 'routine~new' any, '.routine~new(any, ("call beside", "return result"))~call'
  call try 'findProgram' any, '.routine~new(any, ("return 1"))~package~findProgram("beside")'
  call try 'newFile    ' called, '.routine~newFile(called)~call'
  call try 'call       ' called, 'viaCall(called)'
end
exit
viaCall:
  call (arg(1))
  return 'done'
try:
  signal on syntax
  interpret 'answer =' arg(2)
  say arg(1) '->' answer
  return
syntax:
  say arg(1) '-> error' condition('o')~code
  return
"""


def run(rexx, *words, cwd, more=None):
    ended = subprocess.run(
        [str(rexx), *map(str, words)],
        cwd=cwd,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=60,
        env=dict(os.environ, **(more or {})),
    )
    for line in (ended.stdout + ended.stderr).splitlines():
        print("   ", line.decode("utf-8", "backslashreplace"))
    print("    status", ended.returncode, flush=True)


def shown(names):
    return " ".join(sorted(ascii(name) for name in names if not name.isascii()))


def main():
    engines = [("correxxt", Path(sys.argv[1]).resolve()), ("ooRexx", Path(sys.argv[2]).resolve())]
    engines = [engine for engine, given in zip(engines, sys.argv[1:]) if given != "-"]
    for name, rexx in engines:
        subprocess.run([str(rexx), "-v"], check=False)
    if sys.platform == "win32":
        kernel = ctypes.windll.kernel32
        print("ANSI code page", kernel.GetACP(), "OEM", kernel.GetOEMCP(), "console", kernel.GetConsoleOutputCP())
    for name, rexx in engines:
        print(f"== {name}: names")
        work = Path(tempfile.mkdtemp()).resolve()
        for file in ("\u00fc", "\u4e2d", "\u20ac"):
            (work / f"{file}.txt").write_text(f"text of {ascii(file)}\n")
        (work / "\u00fc-dir").mkdir()
        (work / "names.rex").write_text(NAMES)
        (work / "\u00fc.rex").write_text("parse source . . f; say 'runs' c2x(right(f, 8))\n")
        (work / "\u4e2d.rex").write_text("parse source . . f; say 'runs' c2x(right(f, 8))\n")
        more = {"TRIAL_NAME": "\u00fc\u4e2d", "REXX_API_DIR": str(Path(tempfile.mkdtemp()))}
        run(rexx, "names.rex", "\u00fc\u4e2d", cwd=work, more=more)
        print("  now there:", shown(os.listdir(work)))
        for file in ("\u00fc.rex", "\u4e2d.rex"):
            print("  program", ascii(file))
            run(rexx, file, cwd=work, more=more)
        print(f"== {name}: / in a program's name")
        place = Path(tempfile.mkdtemp()).resolve()
        (place / "called.rex").write_text(SIBLING)
        (place / "beside.rex").write_text("return 'beside was found'\n")
        elsewhere = Path(tempfile.mkdtemp()).resolve()
        (elsewhere / "bare.rex").write_text(BARE)
        for given in (str(place / "called.rex"), (place / "called.rex").as_posix(), f"{place}/called.rex"):
            print("  rexx", given)
            run(rexx, given, cwd=elsewhere, more=more)
        run(rexx, elsewhere / "bare.rex", place, cwd=elsewhere, more=more)
        run(rexx, elsewhere / "bare.rex", place.as_posix(), cwd=elsewhere, more=more)


if __name__ == "__main__":
    main()
