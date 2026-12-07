/* r[env.debugging.input.raise]: a RAISE in a line typed at a pause acts
   where the program is stopped. Without RETURN it ends the stopped routine or
   method, so that its caller's trap takes the condition; RAISE ... RETURN
   hands back its value and raises the condition nowhere; a condition that a
   routine the line calls raises ends with the line. A CATCH clause of the
   line does not take a RAISE in the line's own clauses, with RETURN or
   without, nor a RAISE without RETURN in an INTERPRET in the line or in an
   internal routine the line calls. The line that calls the internal routine
   turns tracing off first, so that the routine does not stop (ooRexx stops
   in it, interrexx does not). The trace output, whose
   wording is the interpreter's own, is dropped. */
.traceoutput~destination(.quiet~new)
call probe 'raise user boom'
call probe 'raise halt'
call probe 'say "line"; raise user boom return 5'
call probe 'call h'
call probe 'do; raise user boom; catch user boom; say "the line took it"; end'
call probe 'do; do; raise user boom return 5; end; catch user boom; say "the line took it"; end'
call probe 'do; interpret "raise user boom"; catch user boom; say "the line took it"; end'
call probe 'do; trace o; call gn; catch user boom; say "the line took it"; end'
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
gn: raise user boom
::routine h
  raise user boom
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
