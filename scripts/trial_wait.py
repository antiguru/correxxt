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
engines = [("ours", sys.argv[1]), ("ooRexx", sys.argv[2])] if len(sys.argv) > 2 else []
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
def rest(p, seconds=15):
    out = []
    t = threading.Thread(target=lambda: out.append(p.stdout.read()), daemon=True); t.start()
    try: p.wait(seconds)
    except subprocess.TimeoutExpired: p.kill(); out.append(b"(killed)")
    t.join(3); return b" | ".join(out).decode("latin1").replace("\r\n", " / ")

waits = {"CHARS": "x = p~chars", "LINEIN": "x = p~linein", "CHARIN": "x = p~charin"}
for which, exe in engines:
    exe = str(Path(exe).resolve())
    for m, wait in waits.items():
        p, h = start(exe, "p~open('read')\nsay 'ready'\n" + wait + "\nsay 'answer' x time('e')\n")
        p.stdout.readline(); time.sleep(1)
        a, t0 = cpu(p), now(); time.sleep(10); b = cpu(p)
        ended = p.poll()
        put(h, b"abc\r\n"); print(f"{which} {m}: idle {now()-t0:.1f} s, processor {b-a:.1f} ms, ended early {ended is not None},", rest(p), flush=True)
        k.CloseHandle(h)
        take = "p~linein" if m == "CHARS" else "x"
        p, h = start(exe, f"p~open('read')\nsay 'ready'\ndo 40\n {wait}\n say 'a' {take}\nend\n")
        p.stdout.readline(); gaps = []
        for i in range(40):
            time.sleep(0.05 + 0.0013 * (i % 11)); t0 = now()
            put(h, b"x\r\n" if m != "CHARIN" else b"x"); p.stdout.readline(); gaps.append((now() - t0) * 1000)
        print(f"{which} {m}: answer after the data, ms: median {statistics.median(gaps):.2f}, least {min(gaps):.2f}, most {max(gaps):.2f}", flush=True)
        rest(p); k.CloseHandle(h)
        p, h = start(exe, "p~open('read')\n.local~ticks = 0\nt = .t~new~~go\n" + wait + "\nsay 'ticks' .ticks 'in' time('e')\n.local~done = 1\n::class t\n::method go unguarded\nreply\ndo until .local~hasIndex('DONE')\n call SysSleep 0.1\n .local~ticks = .ticks + 1\nend\n")
        time.sleep(3); put(h, b"abc\r\n"); print(f"{which} {m}: another activity:", rest(p), flush=True); k.CloseHandle(h)
        p, h = start(exe, "p~open('read')\nm = .message~new(.r~new, 'go', 'i', p)\nm~start\ncall SysSleep 1\nm~halt\ncall time 'r'\nx = m~result\nsay 'result' x 'after' time('e')\ncall time 'r'\nsay 'then' p~linein time('e')\n::class r\n::method go\n use arg p\n signal on halt\n " + wait + "\n return 'answered' x\nhalt: return 'halted'\n")
        time.sleep(4); put(h, b"abc\r\n"); time.sleep(0.3); put(h, b"def\r\n"); print(f"{which} {m}: a halt after 1 s, the data after 4 s:", rest(p), flush=True); k.CloseHandle(h)

print("===== a read of no bytes")
def pipes(kind):
    global count
    count += 1
    if kind == "anonymous":
        return _winapi.CreatePipe(None, 0)
    mode = {"byte": 0, "message": 4, "message read as messages": 6}[kind]
    name = rf"\\.\pipe\none-{os.getpid()}-{count}"
    s = k.CreateNamedPipeW(name, 3, mode, 1, 4096, 4096, 0, None)
    c = k.CreateFileW(name, 0xC0000000, 0, None, 3, 0, None)
    if kind == "message read as messages":
        m = w.DWORD(2); k.SetNamedPipeHandleState.argtypes = [w.HANDLE, w.LPVOID, w.LPVOID, w.LPVOID]; k.SetNamedPipeHandleState(c, ctypes.byref(m), None, None)
    return c, s
class Reader:
    def __init__(self, h, before=0):
        self.done = None; self.t0 = now()
        def go():
            self.id = threading.get_native_id(); self.up.set(); time.sleep(before)
            n = w.DWORD(); b = ctypes.create_string_buffer(1)
            ok = k.ReadFile(h, b, 0, ctypes.byref(n), None); e = 0 if ok else ctypes.get_last_error()
            self.done = (bool(ok), e, n.value, round(now() - self.t0, 3))
        self.up = threading.Event(); self.t = threading.Thread(target=go, daemon=True); self.t.start(); self.up.wait()
    def cancel(self):
        t = k.OpenThread(1, False, self.id); ok = k.CancelSynchronousIo(t); e = ctypes.get_last_error(); k.CloseHandle(t); return bool(ok), 0 if ok else e
    def end(self, s=1.5): self.t.join(s); return self.done or "still waiting"
def peek(h):
    n = w.DWORD(); ok = k.PeekNamedPipe(h, None, 0, None, ctypes.byref(n), None); return n.value if ok else -ctypes.get_last_error()
def timed(f):
    r = []; t0 = now(); t = threading.Thread(target=lambda: r.append(f()), daemon=True); t.start(); t.join(1.0)
    return (r[0], round(now() - t0, 3)) if r else "blocked for 1 s"
def take(h, n=20):
    b = ctypes.create_string_buffer(n); m = w.DWORD(); ok = k.ReadFile(h, b, n, ctypes.byref(m), None); return b.raw[:m.value] if ok else ctypes.get_last_error()
for kind in ("byte", "message", "message read as messages", "anonymous"):
    c, s = pipes(kind); r = Reader(c); time.sleep(0.5); put(s, b"abc"); print(kind, "data after 0.5 s:", r.end(), "then held", peek(c), "taken", take(c), flush=True)
    put(s, b"ab"); r = Reader(c); print(kind, "data already there:", r.end(), "held", peek(c), take(c))
    r = Reader(c); time.sleep(0.3); ok = put(s, b""); print(kind, "a write of no bytes:", bool(ok), r.end(), "held", peek(c))
    if r.done is None: put(s, b"q"); r.end()
    print(kind, "clear", peek(c)); 
    if peek(c) > 0: take(c)
    r = Reader(c); time.sleep(0.2); print(kind, "peek while it waits:", timed(lambda: peek(c)))
    d = _winapi.DuplicateHandle(_winapi.GetCurrentProcess(), c, _winapi.GetCurrentProcess(), 0, False, 2)
    print(kind, "peek of a duplicate:", timed(lambda: peek(d)))
    if kind != "anonymous":
        print(kind, "write on it:", timed(lambda: put(c, b"w")), "on a duplicate:", timed(lambda: put(d, b"w")))
    print(kind, "file type:", timed(lambda: k.GetFileType(w.HANDLE(c))))
    print(kind, "cancel:", r.cancel(), r.end(), flush=True); time.sleep(0.2)
    put(s, b"xyz"); time.sleep(0.1); print(kind, "after the cancel:", peek(c), take(c))
    r = Reader(c, 0.5); print(kind, "cancel before the read:", r.cancel(), "then", r.end(1.2), "again", r.cancel(), r.end())
    r = Reader(c); time.sleep(0.3); k.CloseHandle(s); print(kind, "the other side closes:", r.end(), "peek", peek(c), flush=True)
