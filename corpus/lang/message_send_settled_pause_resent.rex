/* A failed send is settled before the sender's FINALLY clause, so a line typed
   at a pause there that sends the message again makes an ordinary second send:
   its targets are sent messageComplete again, and result, hasError and
   errorCondition answer for the line's send, whether it answers a result (the
   first round) or fails again (the second). The trace output, whose wording
   is the interpreter's own, is dropped
   (r[class.message.send.settled.pause]). */
.traceoutput~destination(.sh~new)
lines = .array~of(.array~of('.local~o~ok = 1', 'arg(1)~send', -
  'say "line" arg(1)~completed arg(1)~hasError arg(1)~result'), -
  .array~of('.local~o~arg = "second"', 'arg(1)~send', -
  'say "line" arg(1)~completed arg(1)~hasError'))
do round = 1 to 2
  .debuginput~destination(.in~new(lines[round]))
  .local~o = .t~new
  m = .message~new(.o, 'foo'); m~notify(.n~new)
  do
    call r m
    say 'returned'
  catch syntax
    say 'caught' condition('O')~code condition('O')~additional[1]
  end
  say 'completed' m~completed 'hasError' m~hasError
  if m~hasError then say 'error' m~errorCondition~additional[1]
  else say 'result' m~result 'errorCondition is nil' (m~errorCondition == .nil)
end
exit
::routine r
  use arg m
  do
    m~send
  finally
    trace ?r
    nop
    trace o
  end
::class t
::attribute ok
::attribute arg
::method init
  self~ok = 0
  self~arg = 'first'
::method foo
  if self~ok then return 'good'
  raise syntax 40.1 array(self~arg)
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
