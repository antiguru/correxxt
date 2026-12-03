/* A raised SYNTAX condition whose failed send a FINALLY clause holds keeps
   the DESCRIPTION string and the ADDITIONAL objects its RAISE named, in the
   trap that takes it and in the send's errorCondition, as it does with no
   FINALLY.
   The SIGNAL ON trap is taken both in a caller of a ::routine, which does
   not inherit it, so the FINALLY clause holds the send, and in an internal
   routine, which inherits it, so the trap takes the send directly. */
m = .message~new(.t~new, 'plain')
do
  call held m
catch c = syntax
  call show 'catch', c, m
end
m = .message~new(.t~new, 'objects')
do
  call held m
catch c = syntax
  call show 'catch objects', c, m
end
m = .message~new(.t~new, 'plain')
do
  call nofinally m
catch c = syntax
  call show 'no finally', c, m
end
m = .message~new(.t~new, 'plain')
call signalled m
m = .message~new(.t~new, 'objects')
call signalled m
m = .message~new(.t~new, 'plain')
call routined m
m = .message~new(.t~new, 'objects')
call routined m
exit

routined: procedure
  use arg m
  signal on syntax name routinetrap
  call heldr m
  say 'after heldr'
  return
routinetrap:
  call show 'signal on routine', condition('o'), m
  return

signalled: procedure
  use arg m
  signal on syntax
  call held m
  say 'after held'
  return
syntax:
  call show 'signal on inherited', condition('o'), m
  return

held: procedure
  use arg m
  do
    m~send
  finally
    say 'finally'
  end
  return

nofinally: procedure
  use arg m
  do
    m~send
  catch user zzz
    nop
  end
  return

show: procedure
  use arg label, c, m
  e = m~errorCondition
  say label':' c~code c~description~class '['c~description~makeString']' -
    c~additional~class c~additional~items c~additional[1]~class
  say '  errorCondition:' e~code e~description~class -
    '['e~description~makeString']' e~additional~class e~additional~items
  say '  same:' (e~description == c~description) (e~additional[1] == c~additional[1])
  return

::routine heldr
  use arg m
  do
    m~send
  finally
    say 'finally'
  end
  return

::class t
::method plain
  raise syntax 93.900 additional ('zz') description 'dd'
::method objects
  raise syntax 93.900 additional (.array~of(.t~new, 2)) description (.array~of('x'))
