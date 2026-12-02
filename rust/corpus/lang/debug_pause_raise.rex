/* r[env.debugging.input.raise]: a condition other than SYNTAX that a line
   typed at a pause raises goes on from where the program is stopped. A RAISE
   in the line ends the stopped routine or method, so that its caller's trap
   takes the condition, and RAISE ... RETURN hands back its value. The trace
   output, whose wording is the interpreter's own, is dropped. */
.traceoutput~destination(.quiet~new)
call probe 'raise user boom'
call probe 'raise halt'
call probe 'say "line"; raise user boom return 5'
signal on user boom name method_trapped
.debuginput~destination(.in~new(.array~of('raise user boom', '')))
say .o~new~m
say 'not reached'
exit
method_trapped: say 'method caller trapped' condition('C')
exit
::routine probe
  use arg line
  .debuginput~destination(.in~new(.array~of(line, '')))
  signal on user boom name trapped
  signal on halt name trapped
  call body
  say 'body returned' result
  return
trapped: say 'trapped' condition('C')
  return
::routine body
  trace ?a
  nop
  say 'after the stop'
  return 'normal'
::class o
::method m
  trace ?a
  nop
  return 'after the stop'
::class quiet
::method lineout
  return 0
::class in
::method init
  expose a i
  use arg a
  i = 0
::method linein
  expose a i
  i += 1
  if i > a~items then return ''
  say '[read' i':' a[i]']'
  return a[i]
