/* A failed send whose sender does not take the condition is settled as the
   condition leaves the sender: after the sender's FINALLY clauses, before
   anything in the caller runs, the caller's FINALLY clauses included. */
m = .message~new(.t~new, 'bad')~~notify(.n~new('caller catch'))
do
  do
    call sender m
  finally
    say 'caller clause' m~completed m~hasError
  end
catch syntax
  say 'caller caught' m~completed m~hasError
end
call routines
call trapOff
signal on syntax name inheritedOut
call middle .message~new(.t~new, 'bad')~~notify(.n~new('signal off'))
inheritedOut:
say 'trap in main' condition('C')
call relay
call handlerCaller
exit

sender:
  use arg m
  do
    m~send
  finally
    say 'sender clause' m~completed m~hasError (m~errorCondition)
  end
  return

routines:
  m = .message~new(.t~new, 'bad')~~notify(.n~new('routines'))
  do
    call outerRoutine m
  catch syntax
    say 'routines caught' m~completed m~hasError
  end
  return

trapOff:
  m = .message~new(.t~new, 'bad')~~notify(.n~new('trap above'))
  signal on syntax name trapOffOut
  call middleOff m
trapOffOut:
  say 'trap above taken' m~completed m~hasError
  return
middleOff:
  use arg m
  signal off syntax
  do
    call sender m
  finally
    say 'middle clause' m~completed m~hasError
  end
  return

middle:
  use arg m
  do
    call senderOff m
  finally
    say 'middle clause' m~completed m~hasError
  end
  return
senderOff:
  use arg m
  signal off syntax
  call sender m
  return

relay:
  m = .message~new(.t~new, 'bad')~~notify(.n~new('inner'))
  m2 = .message~new(.v~new, 'relay', 'I', m)~~notify(.n~new('outer'))
  signal on syntax name relayOut
  do
    m2~send
  finally
    say 'relay clause' m~hasError m2~hasError
  end
relayOut:
  say 'relay taken' m~hasError m2~hasError
  return

handlerCaller:
  m = .message~new(.t~new, 'bad')~~notify(.n~new('handler caller'))
  signal on syntax name handlerOut
  call withHandler m
handlerOut:
  say 'handler caller taken' m~completed m~hasError
  return

::routine outerRoutine
use arg m
do
  call innerRoutine m
finally
  say 'outer routine clause' m~completed m~hasError
end

::routine innerRoutine
use arg m
do
  m~send
finally
  say 'inner routine clause' m~completed m~hasError
end

::routine withHandler
use arg m
call on notready name notReady
do
  x = linein('/nonexistent/settled/zz') || m~send
finally
  say 'handler clause' m~completed m~hasError
end
exit
notReady:
  say 'notready handler' m~completed m~hasError
  return

::class v
::method relay
  use arg m
  do
    m~send
  finally
    say 'relay method clause' m~completed m~hasError
  end

::class t
::method bad
  return 1/0
::class n inherit MessageNotification
::method init
  expose name
  use arg name
::method messageComplete
  expose name
  say 'notified' name arg(1)~completed arg(1)~hasError
