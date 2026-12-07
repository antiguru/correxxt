/* EXIT with a value in a CALL ON handler after the REPLY's split is 98.937
   on the continuation; the sender already has its result. The rest of the
   method waits until the sender has shown it. */
shown = .EventSemaphore~new
say 'got' .k~new~m(shown)
shown~post
call SysSleep 0.3
say 'main end'
::class k
::method m
  use arg shown
  call on notready name nr
  reply 'v'
  shown~wait
  x = linein('/nonexistent/file/x')
  say 'rest'
  return
nr:
  say 'handler'
  exit 'x'
