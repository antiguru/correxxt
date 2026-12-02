/* A message sent again while an earlier failed send of it waits to be settled
   is settled by the new send alone: its targets are sent messageComplete once
   for it, and the earlier condition leaving the code that made both sends
   does not settle it again. */
o = .t~new
m = .message~new(o, 'foo'); m~notify(.note~new)
do
  call resend o, m, 1
catch syntax
  say 'caught' condition('O')~code
  say 'hasError' m~hasError 'result' m~result
  say 'errorCondition is nil' (m~errorCondition == .nil)
end
o = .t~new
m = .message~new(o, 'foo'); m~notify(.note~new)
do
  call resend o, m, 0
catch syntax
  say 'caught' condition('O')~additional[1]
  say 'hasError' m~hasError 'completed' m~completed
  say 'errorCondition' m~errorCondition~additional[1]
end
exit
::routine resend
  use arg o, m, ok
  do
    m~send
  finally
    say 'finally starts, completed' m~completed
    o~ok = ok
    o~arg = 'second'
    do
      m~send
      say 'sent again, hasError' m~hasError 'result' m~result
    catch syntax
      say 'failed again, hasError' m~hasError m~errorCondition~additional[1]
    end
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
::class note inherit MessageNotification
::method messageComplete
  say 'messageComplete'
