"""Trial: the bytes with which ooRexx on Windows ends the lines it writes. Not for main."""

from pathlib import Path
import subprocess
import sys
import tempfile

# Each program writes to standard output, standard error or the file given as its argument.
PROGRAMS = {
    "SAY": "say 'one'; say 'two'; say ''; say",
    "SAY with a line feed inside": "say 'a' || '0a'x || 'b' || '0d0a'x || 'c'",
    ".output~say, ~lineout, ~charout": ".output~say('one'); .output~lineout('two'); .output~charout('three')",
    "LINEOUT to standard output": "call lineout , 'one'; call lineout , 'two'",
    ".stdout~lineout": ".stdout~lineout('one')",
    ".error~say, ~lineout": ".error~say('one'); .error~lineout('two')",
    "SAY to .output replaced by .stderr": ".output~destination(.stderr); say 'one'",
    "PARSE PULL's prompt line, queue": "say 'q'; parse pull x; say '['x || ']'",
    "trace r": "trace r\nx = 1\nsay x",
    "trace r, a command": "trace c\n'echo hi'",
    "trace ?r, prompt, input at its end": "trace ?r\nx = 1\ny = 2",
    "error report": "say 1/0",
    "error report, two levels": "call inner\nexit\ninner:\nsay 1/0\nreturn",
    "translation error": "say 1 +",
    "LINEOUT to a file": "parse arg file\ncall lineout file, 'one'; call lineout file, 'two'; call lineout file",
    "Stream~lineout, ~say, ~arrayOut": "parse arg file\ns = .stream~new(file); s~open('write replace')\ns~lineout('one'); s~say('two'); s~arrayOut(.array~of('three', 'four')); s~close",
    "Stream~arrayOut, chars": "parse arg file\ns = .stream~new(file); s~open('write replace')\ns~arrayOut(.array~of('three', 'four'), 'chars'); s~close",
    ".File~writeLines": "parse arg file\n.File~writeLines(file, .array~of('one', 'two'), 'R')",
    ".File~writeLines, line feed inside": "parse arg file\n.File~writeLines(file, .array~of('a' || '0a'x || 'b'), 'R')",
    ".File~writeLines, appended": "parse arg file\ncall charout file, 'x'; call charout file\n.File~writeLines(file, .array~of('one'))",
    "SysDumpVariables, simple, compound, stem": "parse arg file\na = 'one'; b.1 = 'two'; b.k = 'three'; c. = 'four'\nd = 'line' || '0a'x || 'feed'\ne = ''\ncall SysDumpVariables file",
    "SysDumpVariables to standard output": "a = 'one'\ncall SysDumpVariables",
    "ADDRESS WITH OUTPUT STREAM": "parse arg file\naddress system 'echo one' with output stream (file)",
    "ADDRESS WITH OUTPUT STREAM from a Rexx handler's say": "parse arg file\naddress system 'echo one& echo two' with output append stream (file) error stream (file'.e')",
    "ADDRESS WITH INPUT STEM, read by sort": "i.0 = 2; i.1 = 'b'; i.2 = 'a'\naddress system 'sort' with input stem i.",
    "command's own output": "address system 'echo one'",
    "makeString of an array": "call charout , .array~of('a', 'b')~makeString",
    ".endOfLine, .RexxInfo~endOfLine": "call charout , c2x(.endOfLine) c2x(.RexxInfo~endOfLine)",
}
WRITERS = "call charout , '<' || c2x(.endOfLine) c2x(.RexxInfo~endOfLine) '>'\nsay 'one'\ncall lineout file'.1', 'one'; call lineout file'.1'\n.File~writeLines(file, .array~of('one', 'two'), 'R')\ns = .stream~new(file'.2'); s~open('write replace'); s~arrayOut(.array~of('one', 'two')); s~close\ndrop s\ncall SysDumpVariables file'.3'\ncall charout , '<' || .array~of('a', 'b')~makeString || '>'\n.error~say('err')\ntrace r\nx = 1\n"
for where, change in {
    ".environment~endOfLine = 'XY'": ".environment~endOfLine = 'XY'",
    ".environment['ENDOFLINE'] = 'XY'": ".environment['ENDOFLINE'] = 'XY'",
    ".local~endOfLine = 'XY'": ".local~endOfLine = 'XY'",
    ".local~endOfLine = '0a'x": ".local~endOfLine = '0a'x",
    ".environment~endOfLine = .nil": ".environment~endOfLine = .nil",
    ".environment~remove('ENDOFLINE')": ".environment~remove('ENDOFLINE')",
}.items():
    PROGRAMS["replaced: " + where] = f"parse arg file\nsignal on syntax\n{change}\n{WRITERS}exit\nsyntax: trace off; say 'Error' condition('o')~code 'line' sigl"


def main():
    rexx = str(Path(sys.argv[1]).resolve())
    rexxc = str(Path(sys.argv[1]).resolve().with_name(Path(sys.argv[1]).name.replace("rexx", "rexxc")))
    with tempfile.TemporaryDirectory() as directory:
        directory = Path(directory).resolve()
        for index, (shown, text) in enumerate(PROGRAMS.items()):
            program = directory / f"p{index}.rex"
            program.write_bytes(text.replace("\n", "\r\n").encode() + b"\r\n")
            out = directory / f"o{index}"
            done = subprocess.run([rexx, str(program), str(out)], input=b"", capture_output=True, check=False, cwd=directory, timeout=60)
            print(f"== {shown}, status {done.returncode}")
            show("stdout", done.stdout, directory)
            show("stderr", done.stderr, directory)
            for file in sorted(directory.glob(f"o{index}*")):
                if file.name.split(".")[0] == f"o{index}":
                    show("file" + file.name.removeprefix(f"o{index}"), file.read_bytes(), directory)
        for shown, arguments in {"rexx -v": [rexx, "-v"], "rexx with no program": [rexx], "rexx none.rex": [rexx, "none.rex"],
                                 "rexxc, translation error": [rexxc, str(directory / "p13.rex")], "rexxc, usage": [rexxc]}.items():
            done = subprocess.run(arguments, input=b"", capture_output=True, check=False, cwd=directory, timeout=60)
            print(f"== {shown}, status {done.returncode}")
            show("stdout", done.stdout, directory)
            show("stderr", done.stderr, directory)


def show(name, data, directory):
    if data:
        data = data.replace(str(directory).encode(), b"TMP")
        crlf, lf, cr = data.count(b"\r\n"), data.count(b"\n"), data.count(b"\r")
        print(f"  {name} {len(data)} CRLF {crlf} LF alone {lf - crlf} CR alone {cr - crlf} end {data[-4:].hex()}\n    {data[:420]!r}")


main()
