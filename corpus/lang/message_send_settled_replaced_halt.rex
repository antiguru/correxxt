/* An untrapped HALT that a FINALLY clause raises ends the program as error
   4.1, and the failed send was already settled with its own condition object
   before the clause ran (r[class.message.send.settled.replaced]). */
m = .message~new(.t~new, 'foo')
m~notify(.note~new)
call f m
say 'not reached'
exit
::routine f
  use arg m
  do
    m~send
  finally
    say 'finally' m~completed m~hasError
    raise halt
  end
::class t
::method foo
  raise syntax 40.1 array('first')
::class note inherit MessageNotification
::method messageComplete
  e = arg(1)~errorCondition
  say 'messageComplete' arg(1)~hasError e~condition e~code e~additional[1]
