"""Trial: what a wait for a pipe's data costs, how fast it ends, and what Windows allows."""
import faulthandler, _winapi, ctypes, os, statistics, subprocess, sys, tempfile, threading, time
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

# Each case: the messages the server writes, what the program does, and what it says.
SHOW = "say {0} '|' p~state p~description~word(1)\n"
cases = {
  "whole line": ([b"abc\r\n"], "v = p~linein; say '[' || v || ']'\n"),
  "two lines in one message": ([b"c\r\nd\r\n"], "v = p~linein; say '[' || v || ']'\nx = p~linein; say '[' || v || ']'\n"),
  "a line in two messages": ([b"c", b"d\r\n"], "v = p~linein; say '[' || v || ']'\n"),
  "charin 2 of 2": ([b"ab"], "v = p~charin(, 2); say '[' || v || ']'\n"),
  "charin 1 of 3, then 2": ([b"abc"], "v = p~charin; say '[' || v || ']' p~state\nx = p~charin(, 2); say '[' || v || ']'\n"),
  "chars, then charin 3": ([b"abc"], "v = p~chars; say v p~state\nx = p~charin(, 3); say '[' || v || ']'\n"),
  "lines, then linein": ([b"abc\r\n"], "v = p~lines; say v p~state\nx = p~linein; say '[' || v || ']'\n"),
  "line of 9000": ([b"x" * 9000 + b"\r\n"], "v = p~linein; say length(v)\n"),
  "charin 100 of 9000": ([b"y" * 9000], "v = p~charin(, 100); say length(v) p~state\nx = p~charin(, 8900); say length(v)\n"),
}
def run(exe, messages, act, machine, mode):
    global count
    count += 1
    name = rf"pipe\\msg-{os.getpid()}-{count}".replace("\\\\", "\\")
    h = k.CreateNamedPipeW("\\\\.\\" + name, 3, mode, 1, 65536, 65536, 0, None)
    f = work / f"m{count}.rex"
    f.write_text("p = .stream~new(value('PIPE', , 'ENVIRONMENT'))\nsay p~open('read')\ncall SysSleep 0.3\n" + act + "say p~state p~description\n")
    api = work / Path(exe).parent.name; api.mkdir(exist_ok=True)
    p = subprocess.Popen([exe, str(f)], env=dict(os.environ, PIPE="\\\\" + machine + "\\" + name, REXX_API_DIR=str(api)), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, bufsize=0)
    t = threading.Thread(target=lambda: _winapi.ConnectNamedPipe(h, 0), daemon=True); t.start(); t.join(5)
    if t.is_alive(): p.kill(); return "never opened it: " + rest(p, 3)
    w_ = threading.Thread(target=lambda: [put(h, m) for m in messages], daemon=True); w_.start(); w_.join(2)
    out = ("(write blocked) " if w_.is_alive() else "") + rest(p, 3); threading.Thread(target=lambda: k.CloseHandle(h), daemon=True).start(); return out
print("start", engines, flush=True)
for mode, machine in ((4, "."), (4, "localhost"), (0, "localhost")):
    for case, (messages, act) in cases.items():
        for which, exe in engines:
            try: print({4: "message", 0: "byte"}[mode], machine, "/", case, "/", which + ":", run(str(Path(exe).resolve()), messages, act, machine, mode), flush=True)
            except Exception as e: print(mode, machine, case, which, "failed", repr(e), flush=True)
os._exit(0)
