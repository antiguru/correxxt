"""Trial: files whose names differ only in case, on both engines on Windows and macOS. Not for main."""

from pathlib import Path
import platform
import subprocess
import sys
import tempfile

ASKED = """a = .File~new('A.TXT')
b = .File~new('a.txt')
say 'isCaseSensitive' a~isCaseSensitive
say '=' (a = b) '==' (a == b) 'compareTo' a~compareTo(b)
say 'same hashCode' (a~hashCode == b~hashCode)
s = .Set~new
s~put(a)
say 'Set hasIndex other' s~hasIndex(b)
t = .Table~new
t[a] = 'x'
say 'Table at other' (t[b] \\== .nil)
"""
MORE = """say 'class isCaseSensitive' .File~isCaseSensitive '.RexxInfo~caseSensitiveFiles' .RexxInfo~caseSensitiveFiles
do pair over .array~of(.array~of('A.TXT', 'a.txt'), .array~of('a.txt', 'a.txt'), .array~of('DIR/f', 'dir/f'), .array~of('a.txt', 'b.txt'), .array~of('B.TXT', 'a.txt'), .array~of('C396'x, 'C3B6'x), .array~of('_', 'A'), .array~of('_', 'a'))
  a = .File~new(pair[1]); b = .File~new(pair[2])
  say pair[1] pair[2] ': isCaseSensitive' a~isCaseSensitive b~isCaseSensitive '=' (a = b) '==' (a == b) '\\=' (a \\= b) '\\==' (a \\== b) '<>' (a <> b) -
    'compareTo' a~compareTo(b) b~compareTo(a) 'hash alike' (a~hashCode == b~hashCode)
  do class over .array~of(.Set, .Table, .Relation, .Bag, .IdentityTable, .Directory, .StringTable)
    call try class, a, b
  end
  say '   Array hasItem other' .array~of(a)~hasItem(b) 'List' .list~of(a)~hasItem(b) 'Queue' .queue~of(a)~hasItem(b)
  say '   hashCode as the path string''s' (a~hashCode == a~absolutePath~hashCode) 'as its upper case' (a~hashCode == a~absolutePath~upper~hashCode) 'as its lower case' (a~hashCode == a~absolutePath~lower~hashCode)
end
exit
try: procedure
  use arg class, a, b
  signal on syntax
  m = class~new
  m[a] = a
  say '  ' class~id 'hasIndex same' m~hasIndex(a) 'hasIndex other' m~hasIndex(b) 'hasItem other' m~hasItem(b)
  m[b] = b
  say '  ' class~id 'items after both' m~items
  return
syntax: say '  ' class~id 'Error' condition('o')~code
  return
"""
DISK = """say 'in' directory()
do name over .array~of('a.txt', 'A.TXT', 'SUB', 'sub/', 'SUB/B.TXT', 'SUB/none.txt', 'NONE/B.TXT', 'A LONG FILE NAME.TXT', 'ALONGF~1.TXT', 'SUB/../A.TXT')
  f = .File~new(name)
  say name ': exists' f~exists 'name' f~name 'path' f~path 'absolute' f~absolutePath 'parent' f~parent 'qualify' qualify(name)
end
say 'directory(SUB)' directory('SUB')
call directory '..'
f = .File~new('SUB')
say 'listFiles' f~listFiles[1]~absolutePath
call SysFileTree 'SUB/B.TXT', 's.', 'FO'
say 'SysFileTree' s.0 s.1
a = .File~new('cased/A.TXT'); b = .File~new('cased/a.txt')
say 'in cased: isCaseSensitive' a~isCaseSensitive '=' (a = b) 'compareTo' a~compareTo(b) 'hash alike' (a~hashCode == b~hashCode) 'against sub' (a = .File~new('sub/A.TXT'))
"""


def main():
    print(platform.platform())
    for engine, rexx in (("correxxt", sys.argv[1]), ("ooRexx r14327", sys.argv[2])):
        rexx = str(Path(rexx).resolve())
        for shown, make in (("no such files", False), ("a.txt is there", True)):
            with tempfile.TemporaryDirectory() as directory:
                directory = Path(directory).resolve()
                if make:
                    (directory / "a.txt").write_text("x")
                    (directory / "A long file name.txt").write_text("x")
                    (directory / "Sub").mkdir()
                    (directory / "Sub" / "b.txt").write_text("x")
                    (directory / "cased").mkdir()
                    if sys.platform == "win32":
                        cased = subprocess.run(["fsutil", "file", "setCaseSensitiveInfo", str(directory / "cased"), "enable"], capture_output=True, check=False)
                        print("fsutil", cased.returncode, cased.stdout)
                for name, text in (("asked", ASKED), ("more", MORE), ("disk", DISK)):
                    program = directory / f"{name}.rex"
                    program.write_text(text)
                    done = subprocess.run([rexx, str(program)], capture_output=True, check=False, cwd=directory, timeout=60, stdin=subprocess.DEVNULL)
                    print(f"== {engine}, {shown}, {name}, status {done.returncode}")
                    sys.stdout.write(ascii((done.stdout + done.stderr).decode("utf-8", "replace").replace("\r", ""))[1:-1].replace("\\n", "\n"))


main()
