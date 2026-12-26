"""Trial: message catalogs of the system's `gencat`, read by ooRexx on macOS. Not for main."""

from pathlib import Path
import platform
import subprocess
import sys
import tempfile

ASKED = """call lineout 'm.msg', '$set 1'
call lineout 'm.msg', '1 first'
call lineout 'm.msg', '$set 4'
call lineout 'm.msg', '2 fourth two'
call lineout 'm.msg'
address system 'gencat m.cat m.msg'
say '[' || SysGetMessage(1, './m.cat') || ']'
say '[' || SysGetMessageX(4, 2, './m.cat') || ']'
say '[' || SysGetMessage(2, './m.cat') || ']'
call value 'NLSPATH', directory()'/%N', 'ENVIRONMENT'
say '[' || SysGetMessage(1, 'm.cat') || ']'
s = .stream~new('m.cat'); sound = s~charin(1, s~chars); s~close
call charout 'sound.cat', sound; call charout 'sound.cat'
call SysFileDelete 'm.cat'
call charout 'm.cat', sound~left(40); call charout 'm.cat'
say '[' || SysGetMessage(1, './m.cat') || ']'
say '[' || SysGetMessage(1, 'm.cat') || ']'
"""
WIDE = b"""$ a comment
$quote "
$set 1 one
1 "a\\tb\\n"
2 "back\\\\slash \\101 \\"q\\""
3 "two \\
lines"
5 ""
7 plain
$set 3
1 "caf\xc3\xa9 %1 and %2"
100 "hundred"
$set 200
9 "last"
"""
READ_WIDE = """do pair over .array~of(.array~of(1, 1), .array~of(1, 2), .array~of(1, 3), .array~of(1, 4), .array~of(1, 5), .array~of(1, 6), .array~of(1, 7), .array~of(1, 8), .array~of(2, 1), .array~of(3, 1), .array~of(3, 2), .array~of(3, 100), .array~of(200, 9), .array~of(201, 1))
  say pair[1] pair[2] '[' || c2x(SysGetMessageX(pair[1], pair[2], './w.cat', 'A', 'B')) || ']'
end
say 'no catalog [' || SysGetMessage(1, './none.cat') || ']'
"""
CUT = """parse arg file
say 'set 1, 1 [' || SysGetMessage(1, file) || ']'
say 'set 4, 2 [' || SysGetMessageX(4, 2, file) || ']'
"""


def run(command, cwd):
    done = subprocess.run(command, capture_output=True, check=False, cwd=cwd, timeout=60, stdin=subprocess.DEVNULL)
    text = ascii((done.stdout + done.stderr).decode("utf-8", "replace"))[1:-1].replace("\\n", "\n")
    return f"status {done.returncode}\n{text}"


def dump(name, data):
    print(f"-- {name}, {len(data)} bytes")
    for start in range(0, len(data), 16):
        row = data[start:start + 16]
        shown = "".join(chr(byte) if 32 <= byte < 127 else "." for byte in row)
        print(f"{start:08x}  {row.hex(' '):<47}  |{shown}|")


def main():
    rexx = str(Path(sys.argv[1]).resolve())
    print(platform.platform())
    with tempfile.TemporaryDirectory() as directory:
        directory = Path(directory).resolve()
        for name, text in (("asked", ASKED), ("wide", READ_WIDE), ("cut", CUT)):
            (directory / f"{name}.rex").write_text(text)
        print("== asked,", run([rexx, "asked.rex"], directory))
        sound = (directory / "sound.cat").read_bytes()
        dump("m.cat", sound)
        (directory / "w.msg").write_bytes(WIDE)
        print("== gencat w.cat,", run(["gencat", "w.cat", "w.msg"], directory))
        dump("w.msg", WIDE)
        if (directory / "w.cat").exists():
            dump("w.cat", (directory / "w.cat").read_bytes())
        print("== wide,", run([rexx, "wide.rex"], directory))
        for length in sorted({0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 48, 56, 64, 80, len(sound) - 13, len(sound) - 1, len(sound)}):
            (directory / "c.cat").write_bytes(sound[:length])
            print(f"== first {length} bytes,", run([rexx, "cut.rex", "./c.cat"], directory))


main()
