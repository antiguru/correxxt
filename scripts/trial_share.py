"""Trial: what a wait for a pipe's data costs, how fast it ends, and what Windows allows."""
import _winapi, ctypes, os, statistics, subprocess, sys, tempfile, threading, time
from ctypes import wintypes as w
from pathlib import Path
k = ctypes.WinDLL("kernel32", use_last_error=True)
for f, r, a in (("GetProcessTimes", w.BOOL, [w.HANDLE] + [ctypes.POINTER(w.FILETIME)] * 4),
                ("CancelSynchronousIo", w.BOOL, [w.HANDLE]), ("OpenThread", w.HANDLE, [w.DWORD, w.BOOL, w.DWORD]),
                ("ReadFile", w.BOOL, [w.HANDLE, w.LPVOID, w.DWORD, w.LPVOID, w.LPVOID]),
                ("WriteFile", w.BOOL, [w.HANDLE, w.LPCVOID, w.DWORD, w.LPVOID, w.LPVOID]),
                ("PeekNamedPipe", w.BOOL, [w.HANDLE, w.LPVOID, w.DWORD, w.LPVOID, w.LPVOID, w.LPVOID]),
                ("CloseHandle", w.BOOL, [w.HANDLE]),
                ("CreateNamedPipeW", w.HANDLE, [w.LPCWSTR] + [w.DWORD] * 6 + [w.LPVOID]),
                ("CreateFileW", w.HANDLE, [w.LPCWSTR, w.DWORD, w.DWORD, w.LPVOID, w.DWORD, w.DWORD, w.HANDLE])):
    getattr(k, f).restype, getattr(k, f).argtypes = r, a
engines = [a.split("=", 1) for a in sys.argv[1:]]
work = Path(tempfile.mkdtemp())
now = time.perf_counter

def cpu(p):
    t = [w.FILETIME() for _ in range(4)]
    k.GetProcessTimes(int(p._handle), *map(ctypes.byref, t))
    return sum((x.dwHighDateTime << 32 | x.dwLowDateTime) for x in t[2:]) / 1e4

count = 0
def start(exe, source):
    global count
    count += 1
    name = rf"\\.\pipe\wait-{os.getpid()}-{count}"
    h = k.CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 0, None)
    f = work / f"p{count}.rex"
    f.write_text("p = .stream~new(value('PIPE', , 'ENVIRONMENT'))\ncall time 'r'\n" + source)
    api = work / Path(exe).parent.name; api.mkdir(exist_ok=True)
    p = subprocess.Popen([exe, str(f)], env=dict(os.environ, PIPE=name, REXX_API_DIR=str(api)), stdin=subprocess.DEVNULL,
                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT, bufsize=0)
    t = threading.Thread(target=lambda: _winapi.ConnectNamedPipe(h, 0), daemon=True); t.start(); t.join(15)
    return p, h
def put(h, data):
    n = w.DWORD(); return k.WriteFile(h, data, len(data), ctypes.byref(n), None)
def line(p, seconds=15):
    out = []
    t = threading.Thread(target=lambda: out.append(p.stdout.readline()), daemon=True); t.start(); t.join(seconds)
    if not out: p.kill(); raise TimeoutError("no line")
    return out[0]
def rest(p, seconds=15):
    out = []
    t = threading.Thread(target=lambda: out.append(p.stdout.read()), daemon=True); t.start()
    try: p.wait(seconds)
    except subprocess.TimeoutExpired: p.kill(); out.append(b"(killed)")
    t.join(3); return b" | ".join(out).decode("latin1").replace("\r\n", " / ")

import msvcrt
READER = """
::class r
::method go unguarded
use arg s
reply
x = s~linein
say 'read' x 'at' time('e')
"""
TIME = "call time 'r'\n{0}\nsay '{1} took' time('e') 'rc' rc\ncall stream 'stdout', 'c', 'flush'\n"
py = sys.executable
def attempt(label, f):
    try: print(label, f(), flush=True)
    except Exception as e: print(label, "failed:", repr(e), flush=True)
def two_way(exe, act):
    p, h = start(exe, "p~open('both')\nt = .r~new~~go(p)\ncall SysSleep 1\n" + TIME.format(act, "act") + READER)
    got = []
    def serve():
        b = ctypes.create_string_buffer(99); n = w.DWORD()
        if k.ReadFile(h, b, 99, ctypes.byref(n), None): got.append(b.raw[:n.value]); put(h, b"reply\r\n")
    t = threading.Thread(target=serve, daemon=True)
    if act.startswith("x = p~lineout"): t.start()
    time.sleep(6)
    if not got: put(h, b"late\r\n") if not t.is_alive() else p.kill()
    return rest(p, 5)
def shared(exe, act, other="", name="a command"):
    global count
    count += 1
    f = work / f"s{count}.rex"
    f.write_text("rc = '-'\nt = .r~new~~go(.stdin)\ncall SysSleep 1\n" + TIME.format(act, name) + READER)
    api = work / Path(exe).parent.name; api.mkdir(exist_ok=True)
    p = subprocess.Popen([exe, str(f)], env=dict(os.environ, REXX_API_DIR=str(api)), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, bufsize=0)
    time.sleep(6)
    try: p.stdin.write(b"line\r\n")
    except OSError as e: pass
    return rest(p, 6)
def one_handle(exe):
    """Standard input and output are one two-way pipe."""
    global count
    count += 1
    name = rf"\\.\pipe\wait-{os.getpid()}-{count}"
    h = k.CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 0, None)
    c = k.CreateFileW(name, 0xC0000000, 0, None, 3, 0, None)
    f = work / f"o{count}.rex"
    f.write_text("t = .r~new~~go(.stdin)\ncall SysSleep 1\nsay 'ask'\n" + READER.replace("say 'read' x", "say 'read' x"))
    fd = msvcrt.open_osfhandle(c, os.O_BINARY)
    p = subprocess.Popen([exe, str(f)], stdin=fd, stdout=fd, stderr=subprocess.STDOUT)
    os.close(fd)
    t0 = now(); out = []
    def read():
        b = ctypes.create_string_buffer(99); n = w.DWORD()
        while k.ReadFile(h, b, 99, ctypes.byref(n), None): out.append((round(now() - t0, 2), b.raw[:n.value]))
    # The server's handle is synchronous too, so its write goes first where nothing came.
    b = threading.Thread(target=read, daemon=True)
    n = w.DWORD()
    for _ in range(50):
        k.PeekNamedPipe(h, None, 0, None, ctypes.byref(n), None)
        if n.value: break
        time.sleep(0.1)
    came = n.value > 0 and round(now() - t0, 2)
    put(h, b"line\r\n"); b.start()
    try: p.wait(8)
    except subprocess.TimeoutExpired: p.kill(); out.append("(killed)")
    b.join(2)
    return f"SAY during the wait came {came}: {out}"
for which, exe in engines:
    exe = str(Path(exe).resolve())
    for name, act in {"write": "x = p~lineout('ask')", "state": "x = p~state", "chars": "x = p~chars", "query": "x = p~query('exists')"}.items():
        attempt(f"{which} two-way pipe, {name}:", lambda: two_way(exe, act))
    (work / "one.rex").write_text("say 1\n")
    commands = {"echo": "'echo hi'", "cmd": "'cmd /c ver'", "where": "'where cmd'", "python": f"'\"{py}\" -c \"print(1)\"'",
                "findstr": "'findstr zzz C:\\Windows\\win.ini'", "powershell": "'powershell -NoProfile -Command 1'", "git": "'git --version'",
                "itself": f"'\"{exe}\" \"{work / 'one.rex'}\"'", "direct": f"address path '\"{py}\" -c \"print(1)\"'",
                "stdin given": "'cmd /c ver < nul'"}
    for name, act in commands.items():
        attempt(f"{which} shared input, {name}:", lambda: shared(exe, act))
    attempt(f"{which} another stream on standard input:", lambda: shared(exe, "q = .stream~new('stdin'); x = q~state q~query('exists')", name="state"))
    attempt(f"{which} one handle for input and output:", lambda: one_handle(exe))
os._exit(0)
