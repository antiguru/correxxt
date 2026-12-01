/* A failed send that code other than the code that made it sends again while
   it waits to be settled is settled by the new send alone, whoever sends it
   again: another activity, or a routine or method the waiting code calls. Its
   targets are sent messageComplete once, and result, hasError and
   errorCondition answer for the new send only, whether it answers a result or
   fails again (Deviation 189: ooRexx notifies twice and keeps the first
   error). */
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
