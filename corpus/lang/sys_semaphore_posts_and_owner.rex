/* What a RexxUtil semaphore counts and who owns a lock: every post ends one
   wait, a time below 0 waits for nothing and uses no post, and a lock has no
   owner, so that its holder can't take it twice and a release always frees it. */
numeric digits 20
e = SysCreateEventSem()
say 'two posts' SysPostEventSem(e) SysPostEventSem(e),
  'three waits' SysWaitEventSem(e, 20) SysWaitEventSem(e, 20) SysWaitEventSem(e, 20)
say 'a post' SysPostEventSem(e) 'waits of -1 and 20' SysWaitEventSem(e, -1) SysWaitEventSem(e, 20)
m = SysCreateMutexSem('')
say 'two requests' SysRequestMutexSem(m, 20) SysRequestMutexSem(m, 20)
say 'three releases' SysReleaseMutexSem(m) SysReleaseMutexSem(m) SysReleaseMutexSem(m)
say 'no SysPulseEventSem' rxfuncquery('SysPulseEventSem')
call SysCloseEventSem e
call SysCloseMutexSem m
