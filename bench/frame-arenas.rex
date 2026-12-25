/* Retain many activity register arenas together. Run as
   rexx bench/frame-arenas.rex 400
   and measure peak RSS (not only the heap's reported bytes). */
parse arg n
if n = '' then n = 400
gate = .EventSemaphore~new
messages = .Array~new
do i = 1 to n
  messages~append(.worker~new~start('work', gate))
end
/* Let started activities park while the main activity retains them. */
call SysSleep 0.2
gate~post
completed = 0
do m over messages
  completed = completed + m~result
end
say 'completed' completed
exit

::class worker
::method work
  use strict arg gate
  gate~wait
  return 1
