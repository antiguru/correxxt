/* A failed send whose condition another condition replaces in a FINALLY
   clause of the code that made it was settled with its own condition object
   before that clause ran (r[class.message.send.settled.replaced]). */
call row 'user, caller catch'
do; call replUser .m; catch user boom; say 'caller caught' condition('C'); end
call report
call row 'user, caller call on'
call on user boom name h1
call replUser .m
call off user boom
call report
call row 'user, caller signal on'
call callerSigOn
call report
call row 'user, untrapped'
call replUser .m
say 'after call'
call report
call row 'halt, caller catch'
do; call replHalt .m; catch halt; say 'caller caught halt'; end
call report
call row 'error, caller catch'
do; call replError .m; catch error; say 'caller caught error'; end
call report
call row 'syntax, caller catch'
do; call replSyntax .m; catch syntax; say 'caller caught' condition('O')~code; end
call report
call row 'same code, caller catch'
do
  call replSyntaxSame .m
catch syntax
  say 'caller caught' condition('O')~code condition('O')~additional[1]
end
call report
call row 'finally catches its own'
do; call finCatchSyntax .m; catch syntax; say 'caller caught' condition('O')~code; end
call report
call row 'novalue, sender trap set before'
call novalueBefore .m
say 'returned' result
call report
call row 'novalue, sender trap set in finally'
call novalueInFinally .m
say 'returned' result
call report
call row 'novalue, catch in sender'
call novalueCatch .m
call report
call row 'novalue, sender trap past an outer finally'
call novalueOuter .m
say 'returned' result
call report
call row 'outer finally of the sender'
do; call outerFinally .m; catch user boom; say 'caller caught' condition('C'); end
call report
call row 'internal routine, the raise ends the program'
call iReplUser
say 'not reached'
exit
h1:
  say 'call on handler' condition('C') .m~completed .m~hasError
  return
iReplUser:
  do
    .m~send
  finally
    say 'internal, finally' .m~completed
    raise user boom
  end
  return
::routine row
  use arg name
  say '--' name
  m = .message~new(.t~new, 'foo')
  m~notify(.note~new)
  .local~m = m
::routine report
  m = .m
  say 'completed' m~completed 'hasError' m~hasError
  e = m~errorCondition
  if e == .nil then say 'errorCondition nil'
  else say 'errorCondition' e~condition e~code e~additional[1] -
    'instruction' (e~hasIndex('INSTRUCTION'))
  signal on syntax name raised
  say 'result' m~result
  return
raised:
  say 'result raised' condition('O')~code condition('O')~additional[1]
  return
::routine callerSigOn
  signal on user boom name trapped
  call replUser .m
  return
trapped:
  say 'caller trapped' condition('C') .m~completed
  return
::routine replUser
  use arg m
  do
    m~send
  finally
    say 'finally' m~completed m~hasError
    raise user boom
  end
::routine replHalt
  use arg m
  do
    m~send
  finally
    raise halt
  end
::routine replError
  use arg m
  do
    m~send
  finally
    raise error 7
  end
::routine replSyntax
  use arg m
  do
    m~send
  finally
    x = 1/0
  end
::routine replSyntaxSame
  use arg m
  do
    m~send
  finally
    raise syntax 40.1 array('second')
  end
::routine finCatchSyntax
  use arg m
  do
    m~send
  finally
    do
      x = 1/0
    catch syntax
      say 'finally caught' condition('O')~code m~completed m~hasError
    end
  end
::routine novalueBefore
  use arg m
  signal on novalue name nv
  do
    m~send
  finally
    y = zz
  end
  return 'fell through'
nv:
  say 'sender trapped' condition('C') m~completed m~hasError
  return 'from trap'
::routine novalueInFinally
  use arg m
  do
    m~send
  finally
    signal on novalue name nv
    y = zz
  end
  return 'fell through'
nv:
  say 'sender trapped' condition('C') m~completed m~hasError
  return 'from trap'
::routine novalueCatch
  use arg m
  do
    do
      m~send
    finally
      y = zz
    end
  catch novalue
    say 'sender caught' condition('C') m~completed m~hasError
  end
::routine novalueOuter
  use arg m
  signal on novalue name nv
  do
    do
      m~send
    finally
      y = zz
    end
  finally
    say 'outer finally' m~completed m~hasError
  end
  return 'fell through'
nv:
  say 'sender trapped' condition('C') m~completed m~hasError
  return 'from trap'
::routine outerFinally
  use arg m
  do
    do
      m~send
    finally
      raise user boom
    end
  finally
    say 'outer finally' m~completed m~hasError
  end
::class t
::method foo
  raise syntax 40.1 array('first')
::class note inherit MessageNotification
::method messageComplete
  e = arg(1)~errorCondition
  say 'messageComplete' arg(1)~hasError e~condition e~code e~additional[1]
