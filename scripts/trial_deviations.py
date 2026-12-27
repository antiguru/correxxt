"""Trial: what both engines do where a Deviation is to say it, on Windows and macOS. Not for main."""

from pathlib import Path
import platform
import subprocess
import sys
import tempfile

SEMAPHORES = r"""
numeric digits 20
do name over .array~of('SysCreateEventSem', 'SysOpenEventSem', 'SysPostEventSem', 'SysResetEventSem', 'SysWaitEventSem', 'SysCloseEventSem', 'SysPulseEventSem', -
    'SysCreateMutexSem', 'SysOpenMutexSem', 'SysRequestMutexSem', 'SysReleaseMutexSem', 'SysCloseMutexSem')
  say 'there' name (rxfuncquery(name) = 0)
end
call t "kind(SysCreateEventSem())"
call t "kind(SysCreateEventSem(''))"
call t "kind(SysCreateEventSem('', 1))"
call t "kind(SysCreateMutexSem(''))"
call t "kind(SysCreateEventSem(.nil))"
call t "kind(SysCreateEventSem('', 1, 2))"
call t "SysOpenEventSem('')"
call t "SysOpenMutexSem('')"
call t "SysOpenEventSem('//')"
.local~e = SysCreateEventSem()
call t "'wait, no post' SysWaitEventSem(.e, 20)"
call t "'wait -1' SysWaitEventSem(.e, -1)"
call t "'post, post, wait, wait' SysPostEventSem(.e) SysPostEventSem(.e) SysWaitEventSem(.e, 20) SysWaitEventSem(.e, 20)"
call t "'post, reset, wait' SysPostEventSem(.e) SysResetEventSem(.e) SysWaitEventSem(.e, 20)"
call t "'reset, no post' SysResetEventSem(.e)"
.local~m = SysCreateMutexSem('')
call t "'request, request, release, release' SysRequestMutexSem(.m, 20) SysRequestMutexSem(.m, 20) SysReleaseMutexSem(.m) SysReleaseMutexSem(.m) SysReleaseMutexSem(.m)"
call t "'other kind' SysPostEventSem(.m) SysWaitEventSem(.m, 20) SysRequestMutexSem(.e, 20) SysReleaseMutexSem(.e) SysResetEventSem(.m)"
call t "'spelled again' SysPostEventSem('+'.e) SysPostEventSem(.e + 0) SysPostEventSem(' '.e)"
call t "'unknown handle' SysPostEventSem(1234567) SysWaitEventSem(1234567, 20) SysCloseEventSem(1234567) SysRequestMutexSem(1234567, 20) SysReleaseMutexSem(1234567) SysCloseMutexSem(1234567) SysResetEventSem(1234567)"
call t "'close, close, post' SysCloseEventSem(.e) SysCloseEventSem(.e) SysPostEventSem(.e)"
call t "'mutex close, close' SysCloseMutexSem(.m) SysCloseMutexSem(.m)"
call t "SysWaitEventSem('x', 20)"
call t "SysWaitEventSem(SysCreateEventSem(), 'x')"
-- two activities
.local~h = SysCreateEventSem()
do delay over .array~of(0.12, 0.33)
  w = .w~new~start('w', .h)
  call SysSleep delay
  call SysPostEventSem .h
  first = SysWaitEventSem(.h, 1)
  call SysPostEventSem .h
  say 'post, then wait at once in main' first 'the waiter' w~result
  call SysWaitEventSem .h, 20
end
m1 = .w~new~start('w', .h); m2 = .w~new~start('w', .h)
call SysSleep 0.2
call SysPostEventSem .h
say 'two waiters, one post' m1~result m2~result
.local~m = SysCreateMutexSem('')
r = SysRequestMutexSem(.m, 20)
say 'held by main, another releases and requests' r .w~new~start('release', .m)~result .w~new~start('request', .m)~result
exit
t: procedure
  signal on syntax
  interpret 'r =' arg(1)
  say left(arg(1), 40) '->' r
  return
syntax: say left(arg(1), 40) '-> error' condition('o')~code
  return
kind: procedure
  if arg(1) == '' then return 'null string'
  if arg(1) == 0 then return 0
  return 'a handle'
::class w
::method w
  return SysWaitEventSem(arg(1), 700)
::method release
  return SysReleaseMutexSem(arg(1))
::method request
  return SysRequestMutexSem(arg(1), 20)
"""
NAMED = {"named create event": "say 'before'; h = SysCreateEventSem('c5zqevent'); say 'handle' (h \\== '') (h \\== 0) 'open' (SysOpenEventSem('c5zqevent') \\== 0)",
         "named create mutex": "say 'before'; h = SysCreateMutexSem('c5zqmutex'); say 'handle' (h \\== '') (h \\== 0) 'open' (SysOpenMutexSem('c5zqmutex') \\== 0)",
         "open a name nobody made": "say 'before'; say SysOpenEventSem('none-such-c5zq')",
         "create //": "say 'before'; say '['SysCreateEventSem('//')']'", "create a/b": "say 'before'; say '['SysCreateEventSem('a/b')']'",
         "unlimited wait, nobody to post": "say 'before'; say SysWaitEventSem(SysCreateEventSem())"}
SETLOCAL = r"""
here = directory()
call SysMkDir 'sub'
call value 'SPEC_A', 'a0', 'ENVIRONMENT'
say 'setlocal' setlocal() 'again' setlocal()
call directory 'sub'
call value 'SPEC_A', 'a1', 'ENVIRONMENT'
call value 'SPEC_NEW', 'n', 'ENVIRONMENT'
say 'changed' (directory() == here) value('SPEC_A', , 'ENVIRONMENT')
say 'endlocal' endlocal()
say 'after' (directory() == here) value('SPEC_A', , 'ENVIRONMENT') '['value('SPEC_NEW', , 'ENVIRONMENT')']'
say 'endlocal' endlocal() endlocal()
call directory here
call value 'SPEC_A', 'b0', 'ENVIRONMENT'
call r
say 'after a routine' value('SPEC_A', , 'ENVIRONMENT') (directory() == here)
signal on syntax
say setlocal(1)
syntax: say condition('o')~code
exit
::routine r
  call setlocal
  call value 'SPEC_A', 'b1', 'ENVIRONMENT'
  call directory 'sub'
"""
SHARING = r"""
f = 'f.txt'
call lineout f, 'one'; call lineout f, 'two'; call lineout f
say 'readable at first' linein(f) stream(f, 'c', 'close')
do how over .array~of('read', 'write', 'both', 'both append', 'read shared', 'both shared', 'both shareread', 'both sharewrite', 'read shareread', 'implicit linein', 'implicit lineout')
  a = .stream~new(f)
  if how == 'implicit linein' then opened = a~linein~length a~state
  else if how == 'implicit lineout' then opened = a~lineout(, 1) a~state
  else opened = a~open(how)
  line = left(how, 17) 'opened' left(opened, 10)
  do second over .array~of('read', 'both', 'linein')
    b = .stream~new(f)
    if second == 'linein' then got = '[' || b~linein || ']' b~description
    else got = b~open(second)
    b~close
    line = line '|' second got
  end
  a~close
  say line
  call new f
end
s = linein(f)
address system 'type' f with output stem o.
say 'another program while a LINEIN has it open' rc o.0
call SysFileDelete f; say 'delete while open' result
call lineout f
exit
new: call SysFileDelete arg(1); call lineout arg(1), 'one'; call lineout arg(1), 'two'; call lineout arg(1); return
"""
TEMPNAMES = r"""
call SysMkDir 'd'
do pair over .array~of(.array~of('d/x?', 'x'), .array~of('x?', 'x'), .array~of('d?/x', 'x'), .array~of('x*', 'x'), .array~of('x<', 'x'), .array~of('x|', 'x'), .array~of('x"', 'x'), .array~of('x:y', 'x'), .array~of('none/x?', 'x'), .array~of('x?/f', 'x'), .array~of('d/x', 'x'), .array~of('none/x', 'x'), .array~of('d/?', '?'))
  n = SysTempFileName(pair[1], pair[2])
  if n == '' then shown = 'null string'
  else shown = translate(substr(n, length(directory()) + 2), '9999999999', '0123456789') 'exists' SysFileExists(n)
  if n \== '' then shown = shown 'can be made' (stream(n, 'c', 'open write') = 'READY:') stream(n, 'c', 'close')
  say left(pair[1], 10) shown
end
"""


def run(rexx, name, text):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as directory:
        directory = Path(directory).resolve()
        (directory / "program.rex").write_text(text)
        try:
            done = subprocess.run([rexx, "program.rex"], capture_output=True, check=False, cwd=directory, timeout=10, stdin=subprocess.DEVNULL)
            status, out = done.returncode, done.stdout + done.stderr
        except subprocess.TimeoutExpired as late:
            status, out = "still running after 10 s", (late.stdout or b"") + (late.stderr or b"")
        lines = out.decode("cp1252", "replace").replace("\r", "").replace(str(directory), "CWD").splitlines()
        return [f"-- {name}, status {status}", *lines]


def main():
    print(platform.platform())
    programs = {"semaphores": SEMAPHORES, **NAMED, "setlocal": SETLOCAL, "sharing": SHARING, "tempnames": TEMPNAMES}
    engines = [("correxxt", str(Path(sys.argv[1]).resolve())), ("ooRexx r14327", str(Path(sys.argv[2]).resolve()))]
    for name, text in programs.items():
        ours, theirs = (run(rexx, name, text) for _, rexx in engines)
        print(f"== {name}")
        for index in range(max(len(ours), len(theirs))):
            a = ours[index] if index < len(ours) else "(no line)"
            b = theirs[index] if index < len(theirs) else "(no line)"
            print(f"  = {a}" if a == b else f"  ours   {a}\n  ooRexx {b}")


main()
