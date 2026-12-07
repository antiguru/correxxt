/* A mutex acquired before a REPLY stays with the caller: the continuation
   can neither release it nor take it. The continuation waits until the
   caller has shown the reply. */
o = .c~new
m = .MutexSemaphore~new
shown = .EventSemaphore~new
say 'caller' o~f(m, shown)
shown~post
call SysSleep 0.3
say 'caller release' m~release m~release
::class c
::method f unguarded
  use arg m, shown
  say 'acq' m~acquire
  reply 'r'
  shown~wait
  say 'cont release' m~release
  say 'cont acquire0' m~acquire(0)
