/* r[class.message.send.settled]: an INTERPRET in a FINALLY clause that a
   failed send's condition passes through runs after that send was settled.
   The send's notification has come before the clause starts, the string sees
   the message complete, and the caller's CATCH clause takes the condition, as
   with a plain SAY in the FINALLY clause. */
do
  call unhandled .message~new(.t~new, 'boom')
catch syntax
  say 'caught' condition('O')~code
end
::routine unhandled
  use arg m
  m~notify(.n~new)
  do
    m~send
  finally
    interpret 'say "in finally, completed" m~completed'
  end
::class t
::method boom
  raise syntax 40.1 array('x')
::class n inherit MessageNotification
::method messageComplete
  say 'notified' arg(1)~errorCondition~code
