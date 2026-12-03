/* A condition trapped before a REPLY and propagated after it is reported on
 * the method's new activity with the sender's traceback line, which the
 * condition object kept. The rest of the method waits until the sender has
 * shown its result. */
o = .t~new
shown = .EventSemaphore~new
say 'got' o~m(shown)
shown~post
call SysSleep 0.2
say 'main done'
::class t
::method m
  use arg shown
  signal on syntax
  x = 1/0
  return 0
syntax:
  reply 1
  shown~wait
  call s
  return
s:
  say 'cont propagates'
  raise propagate
