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
now = time.perf_counter
count = 0
def put(h, data):
    n = w.DWORD(); return k.WriteFile(h, data, len(data), ctypes.byref(n), None)
threading.Timer(200, lambda: (print('(gave up)', flush=True), os._exit(3))).start()
print("===== a read of no bytes")
def other(h, code):
    """Runs `code` in another process that has a duplicate of `h`."""
    import subprocess, sys
    os.set_handle_inheritable(int(h), True)
    pre = "import ctypes,time;from ctypes import wintypes as w;k=ctypes.WinDLL('kernel32');h=w.HANDLE(%d);n=w.DWORD();t=time.perf_counter();" % int(h)
    p = subprocess.Popen([sys.executable, "-c", pre + code + ";print(r, n.value, round(time.perf_counter()-t,3), flush=True)"], close_fds=False, stdout=subprocess.PIPE)
    try: return p.communicate(timeout=3)[0].decode().strip()
    except subprocess.TimeoutExpired: p.kill(); return "blocked for 3 s"
def pipes(kind):
    global count
    count += 1
    if kind == "anonymous":
        return _winapi.CreatePipe(None, 0)
    mode = {"byte": 0, "message": 4, "message read as messages": 6}[kind.replace("remote ", "")]
    name = rf"\\.\pipe\none-{os.getpid()}-{count}"
    s = k.CreateNamedPipeW(name, 3, mode, 1, 4096, 4096, 0, None)
    c = k.CreateFileW(name.replace('\\\\.\\', '\\\\localhost\\') if 'remote' in kind else name, 0xC0000000, 0, None, 3, 0, None)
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
for kind in ("remote byte", "remote message"):
    c, s = pipes(kind); r = Reader(c); time.sleep(0.5); put(s, b"abc"); print(kind, "data after 0.5 s:", r.end(), "then held", peek(c), "taken", take(c), flush=True)
    put(s, b"ab"); r = Reader(c); print(kind, "data already there:", r.end(), "held", peek(c), take(c))
    r = Reader(c); time.sleep(0.3); ok = put(s, b""); print(kind, "a write of no bytes:", bool(ok), r.end(), "held", timed(lambda: peek(c)))
    if r.done is None: put(s, b"q"); print(kind, "then a write of one:", r.end())
    time.sleep(0.2)
    print(kind, "clear", peek(c)); 
    if peek(c) > 0: take(c)
    r = Reader(c); time.sleep(0.2); print(kind, "peek while it waits:", timed(lambda: peek(c)))
    d = _winapi.DuplicateHandle(_winapi.GetCurrentProcess(), c, _winapi.GetCurrentProcess(), 0, False, 2)
    print(kind, "peek of a duplicate:", timed(lambda: peek(d)))
    if kind != "anonymous":
        print(kind, "write on it:", timed(lambda: put(c, b"w")), "on a duplicate:", timed(lambda: put(d, b"w")))
    print(kind, "another process peeks:", other(c, "r=k.PeekNamedPipe(h,None,0,None,ctypes.byref(n),None)"), "writes:" , other(c, "r=k.WriteFile(h,b'w',1,ctypes.byref(n),None)") if kind != "anonymous" else "-", flush=True)
    print(kind, "file type:", timed(lambda: k.GetFileType(w.HANDLE(c))))
    print(kind, "cancel:", r.cancel(), r.end(), flush=True); time.sleep(0.2)
    put(s, b"xyz"); time.sleep(0.1); print(kind, "after the cancel:", peek(c), take(c))
    r = Reader(c, 0.5); print(kind, "cancel before the read:", r.cancel(), "then", r.end(1.2), "again", r.cancel(), r.end())
    r = Reader(c); time.sleep(0.3); k.CloseHandle(s); print(kind, "the other side closes:", r.end(), "peek", peek(c), flush=True)

os._exit(0)
