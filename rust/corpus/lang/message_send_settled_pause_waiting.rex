/* A line typed at a pause settles only the sends it made: the failed send of
   the paused code was settled before its FINALLY clause ran, so the line sees
   it complete, whether the line's condition ends the line (the first pause)
   or a CATCH clause in the line takes it (the second). The trace output,
   whose wording is the interpreter's own, is dropped. */
.debuginput~destination(.in~new(.array~of( -
  'x = 1/0', 'say "line" arg(1)~completed arg(1)~hasError', '', -
  'do; x = 1/0; catch syntax; say "line caught"; end', -
  'say "line" arg(1)~completed arg(1)~hasError', '')))
.traceoutput~destination(.sh~new)
m = .message~new(.t~new, 'bad'); m~notify(.n~new)
do
  call r m
catch syntax
  say 'caught' condition('O')~code
end
say 'after' m~completed m~hasError (m~errorCondition~code)
exit
::routine r
  use arg m
  do
    m~send
  finally
    trace ?r
    nop
    nop
    trace o
  end
::class t
::method bad
  raise syntax 40.1 array('x')
::class n inherit MessageNotification
::method messageComplete
  say 'notified' arg(1)~completed arg(1)~hasError
::class in
::method init
  expose a i
  use arg a
  i = 0
::method linein
  expose a i
  i += 1
  if i > a~items then return ''
  return a[i]
::class sh
::method lineout
  return 0
