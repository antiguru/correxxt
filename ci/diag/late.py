# Whether a SIGINT during a long loop header is served late: prints, for runs that end without a
# halt, when 'pass 1' came and when the process ended, after the signal.
import random, signal, subprocess, sys, time
rexx, fill = sys.argv[1], sys.argv[2]
open('late.rex', 'w').write(f"a = copies('{fill}', {sys.argv[3]})'1'\nsay 'a'; call SysSleep 0.01\ndo j = 1 to a\n  say 'pass' j\nend\nsay 'b'\n")
took = []
for _ in range(12):
    p = subprocess.Popen([rexx, 'late.rex'], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    p.stdout.readline(); a = time.time(); p.stdout.readline(); b = time.time(); p.stdout.readline(); c = time.time(); p.wait(); d = time.time()
    took.append((b - a, d - c))
work = sorted(t[0] for t in took)[6]
print(f"[{fill}] the header takes {work*1000:.1f} ms, the end after the last line {sorted(t[1] for t in took)[6]*1000:.1f} ms, at most {max(t[1] for t in took)*1000:.1f} ms")
halted = passed = late = 0
for _ in range(400):
    p = subprocess.Popen([rexx, 'late.rex'], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    p.stdout.readline()
    time.sleep(random.uniform(0, work * 1.6))
    try: p.send_signal(signal.SIGINT)
    except ProcessLookupError: pass
    s = time.time()
    line = p.stdout.readline(); l = time.time(); p.wait(); e = time.time()
    if line == b'': halted += 1
    else:
        passed += 1
        if l - s > 0.001:
            late += 1; print(f"  passed {1000*(l-s):.2f} ms after the signal, ended after {1000*(e-s):.2f} ms with {p.returncode}")
print(f"[{fill}] {halted} halted, {passed} passed, {late} of those more than 1 ms after the signal")
