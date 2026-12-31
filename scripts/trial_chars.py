"""Trial: CHARS on a pipe as a message arrives."""
import ctypes, os, random, subprocess, sys, tempfile, threading, time, _winapi
from ctypes import wintypes as w
from pathlib import Path
k = ctypes.WinDLL("kernel32", use_last_error=True)
for f, r, a in (("ReadFile", w.BOOL, [w.HANDLE, w.LPVOID, w.DWORD, w.LPVOID, w.LPVOID]),
                ("WriteFile", w.BOOL, [w.HANDLE, w.LPCVOID, w.DWORD, w.LPVOID, w.LPVOID]),
                ("CloseHandle", w.BOOL, [w.HANDLE]),
                ("CreateNamedPipeW", w.HANDLE, [w.LPCWSTR] + [w.DWORD] * 6 + [w.LPVOID])):
    getattr(k, f).restype, getattr(k, f).argtypes = r, a
engine, runs, tries = str(Path(sys.argv[1]).resolve()), int(sys.argv[2]), int(sys.argv[3])
work = Path(tempfile.mkdtemp())
source = work / "chars.rex"
source.write_text("""parse arg name tries size how act
p = .stream~new(name)
say p~open('both' how)
call time 'r'
do i = 1 to tries
  p~charout('?')
  if act == 'LINES' then c = p~lines; else c = p~chars
  if c \\== 1 then do
    say 'MISS: try' i act 'answers' c p~state p~description
    d = p~charin(, size - 1)
    say 'then' length(d) left(d, 5) right(d, 3) p~state p~description
    exit 3
  end
  d = p~charin(, size)
  if d \\== 'ab'copies('.', size - 3)'c' then do
    say 'LOST: try' i 'reads' length(d) left(d, 5)~c2x right(d, 3)~c2x p~state p~description
    d = p~charin(, 2)
    say 'then' length(d) d p~state p~description
    exit 4
  end
end
say 'all right:' tries time('e')
""")
count = 0
def run(mode, machine, size, delay, tries, how="", act="CHARS", limit=20):
    global count
    count += 1
    name = f"pipe\\chars-{os.getpid()}-{count}"
    h = k.CreateNamedPipeW("\\\\.\\" + name, 3, mode, 1, 65536, 65536, 0, None)
    text = b"ab" + b"." * (size - 3) + b"c"
    def serve():
        _winapi.ConnectNamedPipe(h, 0)
        room, n = ctypes.create_string_buffer(16), w.DWORD()
        while k.ReadFile(h, room, 16, ctypes.byref(n), None) and n.value:
            wait = delay()
            if wait > 0.01: time.sleep(wait)
            else:
                end = time.perf_counter() + wait
                while time.perf_counter() < end: pass
            if not k.WriteFile(h, text, len(text), ctypes.byref(n), None): break
        k.CloseHandle(h)
    threading.Thread(target=serve, daemon=True).start()
    p = subprocess.Popen([engine, str(source), "\\\\" + machine + "\\" + name, str(tries), str(size), how or "shared", act],
                         env=dict(os.environ, REXX_API_DIR=str(work)), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try: out = p.communicate(timeout=limit)[0]
    except subprocess.TimeoutExpired:
        p.kill(); out = p.communicate()[0] + b"(stopped)"
    return out.decode("latin1").replace("\r\n", " / ")
if len(sys.argv) > 4:
    source.write_text('''parse arg name tries size how act
p = .stream~new(name)
say p~open('both' how)
p~charout('?')
c = p~chars
say 'chars' c
do i = 1 to 4; say i p~charin~c2x p~state; end
''')
    for mode, machine in ((0, "."), (4, ".")):
        for size in (4,):
            print("one by one", mode, machine, run(mode, machine, size, lambda: 0.4, 1, "nobuffer", "CHARS", 5), flush=True)
            print("one by one, buffered", mode, machine, run(mode, machine, size, lambda: 0.4, 1, "shared", "CHARS", 5), flush=True)
    os._exit(0)
kinds = ((4, "localhost"), (4, "."), (0, "localhost"))
for how in ("shared", "nobuffer"):
    for mode, machine in kinds:
        for size in (3, 5000):
            for act in ("CHARS", "LINES"):
                print("late", {4: "message", 0: "byte"}[mode], machine, size, how, act, run(mode, machine, size, lambda: 0.4, 1, how, act, 6), flush=True)
for mode, machine in kinds:
    for n in range(runs if machine != "." else 2):
        print("race", {4: "message", 0: "byte"}[mode], machine, run(mode, machine, 3, lambda: random.random() * 0.0008, tries), flush=True)
os._exit(0)
