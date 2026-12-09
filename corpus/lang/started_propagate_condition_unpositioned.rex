/* A started method traps an error and passes it on with RAISE PROPAGATE out
 * of the last level of its activity, from its own body and from an internal
 * routine. No level positions the condition then, so the message's
 * errorCondition has no POSITION, PROGRAM or PACKAGE. */
m = .message~new(.t~new, 'm')
m~start
m~wait
call show m~errorCondition
m = .t~new~start('inner')
m~wait
call show m~errorCondition
exit
show:
  use arg c
  say c~code c~propagated c~position (c~program == .nil),
    c~hasindex('POSITION') c~hasindex('PROGRAM') c~hasindex('PACKAGE'),
    c~traceback~items
  return
::class t
::method m
  signal on syntax
  x = 1 + 'a'
  return
syntax:
  raise propagate
::method inner
  call sub
  return
sub:
  signal on syntax
  x = 2 + 'b'
  return
syntax:
  raise propagate
