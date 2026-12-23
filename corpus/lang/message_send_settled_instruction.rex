/* A failed send's condition object has no INSTRUCTION entry, whatever takes
   the condition: a trap or CATCH clause in the sender, one further out over a
   FINALLY clause, or one in a caller (r[class.message.errorcondition.fixed]). */
call a 0, 0
call a 1, 0
call a 0, 1
call a 1, 1
call b 0
call b 1
m = .message~new(.t~new, 'bad')
do
  do
    m~send
  finally
    say 'inner clause' m~errorCondition~instruction
  end
catch syntax
  say 'caught' m~errorCondition~instruction
end
m = .message~new(.t~new, 'bad')
signal on syntax name h1
call f m
h1: say 'caller trap' m~errorCondition~instruction
m = .message~new(.t~new, 'bad')
do
  call f m
catch syntax
  say 'caller catch' m~errorCondition~instruction
end
m = .message~new(.t~new, 'bad')
signal on syntax name h2
call g m
h2: say 'trap over a clause' m~errorCondition~instruction
m = .message~new(.t~new, 'bad')
signal on syntax name h3
call r m
h3: say 'routine caller trap' m~errorCondition~instruction
m = .message~new(.t~new, 'bad')
signal on syntax name h5
call g2 m
h5: say 'trap past a clause' m~errorCondition~instruction
m = .message~new(.t~new, 'bad')
signal on syntax name h4
x = .v~new~relay(m)
h4: say 'method caller trap' m~errorCondition~instruction
exit
a: procedure
  use arg notify, fin
  m = .message~new(.t~new, 'bad')
  if notify then m~notify(.n~new)
  signal on syntax name ah
  if fin then do
    m~send
  finally
    say 'clause' m~errorCondition~instruction
  end
  else m~send
ah: say 'trap' notify fin m~errorCondition~instruction
  return
b: procedure
  use arg notify
  m = .message~new(.t~new, 'bad')
  if notify then m~notify(.n~new)
  do
    m~send
  catch syntax
    say 'catch' notify m~errorCondition~instruction
  end
  return
f: procedure
  use arg m
  signal off syntax
  do
    m~send
  finally
    say 'sender clause' m~completed
  end
  return
g: procedure
  use arg m
  do
    call f m
  finally
    say 'middle clause' m~errorCondition~instruction
  end
  return
g2: procedure
  use arg m
  signal off syntax
  do
    call f m
  finally
    say 'unhandled middle clause' m~errorCondition~hasIndex('INSTRUCTION')
  end
  return
::routine r
  use arg m
  m~send
::class v
::method relay
  use arg m
  m~send
::class t
::method bad
  x = 1/0
::class n inherit MessageNotification
::method messageComplete
  say 'notified' arg(1)~errorCondition~hasIndex('INSTRUCTION')
