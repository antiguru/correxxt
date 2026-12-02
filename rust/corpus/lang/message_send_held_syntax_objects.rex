/* A raised SYNTAX condition whose failed send a FINALLY clause holds keeps
   the DESCRIPTION and ADDITIONAL objects its RAISE named, in the trap that
   takes it and in the send's errorCondition, as it does with no FINALLY. */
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
exit

signalled: procedure
  use arg m
  signal on syntax
  call held m
  say 'after held'
  return
syntax:
  call show 'signal on', condition('o'), m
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

::class t
::method plain
  raise syntax 93.900 additional ('zz') description 'dd'
::method objects
  raise syntax 93.900 additional (.array~of(.t~new, 2)) description (.array~of('x'))
