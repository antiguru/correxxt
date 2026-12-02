/* A routine or method that the code that made a failed send calls sends the
   message again, on the same activity, and the code then sends it again and
   fails: that last send waits in the code's own list and is settled when its
   condition leaves the code, so the targets are sent messageComplete for it. */
o = .t~new
m = .message~new(o, 'foo'); m~notify(.note~new)
do
  call a o, m, 'routine'
catch syntax
  say 'caught' condition('O')~additional[1]
end
say 'completed' m~completed 'hasError' m~hasError
o = .t~new
m = .message~new(o, 'foo'); m~notify(.note~new)
do
  call a o, m, 'method'
catch syntax
  say 'caught' condition('O')~additional[1]
end
say 'completed' m~completed 'hasError' m~hasError
say 'errorCondition' m~errorCondition~additional[1]
exit

::routine a
  use arg o, m, how
  do
    m~send
  finally
    o~ok = 1
    if how == 'routine' then call b m
    else .h~new~resend(m)
    o~ok = 0; o~arg = 'third'
    m~send
  end

::routine b
  use arg m
  m~send
  say 'b sent, result' m~result

::class h
::method resend
  use arg m
  m~send
  say 'resend sent, result' m~result

::class t
::attribute ok
::attribute arg
::method init
  self~ok = 0; self~arg = 'first'
::method foo
  if self~ok then return 'good'
  raise syntax 40.1 array(self~arg)

::class note inherit MessageNotification
::method messageComplete
  say 'messageComplete' arg(1)~hasError
