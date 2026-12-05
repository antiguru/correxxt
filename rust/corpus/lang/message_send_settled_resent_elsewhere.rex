/* A message whose failed send was settled before the sender's FINALLY clause
   ran may be sent again by any code: another activity, or a routine or method
   the sending code calls. Each send sends the targets messageComplete, and
   result, hasError and errorCondition answer for the latest send only,
   whether it answers a result or fails again
   (r[class.message.send.settled.again]); the earlier failure is not kept
   for a later notification. */
do mode over .array~of('activity ok', 'activity fails', 'routine ok', -
    'routine fails', 'method ok')
  say '--' mode
  o = .t~new
  m = .message~new(o, 'foo'); m~notify(.note~new)
  do
    if mode~word(1) = 'method' then .s~new~run(o, m, mode)
    else call r o, m, mode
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
  use arg o, m, mode
  do
    m~send
  finally
    call again o, m, mode
  end
::routine again
  use arg o, m, mode
  o~ok = (mode~word(2) = 'ok')
  o~arg = 'second'
  if mode~word(1) = 'activity' then do
    say 'sent by another activity:' .h~new~start('resend', m)~result
    return
  end
  do
    m~send
    say 'sent again'
  catch syntax
    say 'failed again' condition('O')~additional[1]
  end
::class s
::method run
  use arg o, m, mode
  do
    m~send
  finally
    call again o, m, mode
  end
::class h
::method resend
  use arg m
  do
    m~send
  catch syntax
    return 'failed again' condition('O')~additional[1]
  end
  return 'sent again'
::class t
::attribute ok
::attribute arg
::method init
  self~ok = 0
  self~arg = 'first'
::method foo
  if self~ok then return 'good'
  raise syntax 40.1 array(self~arg)
::class note inherit MessageNotification
::method messageComplete
  say 'messageComplete' arg(1)~completed arg(1)~hasError
