/* r[env.debugging.input.raise]: a CATCH clause in a line typed at a pause
   takes a condition raised while the line runs, though no trap of the
   program does: a NOVALUE of the line, past a FINALLY clause of the line
   too, a condition a routine the line calls raises, one that a RAISE
   ... RETURN in an internal routine the line calls raises in the line, and
   one that a RAISE ... RETURN in an INTERPRET in the line raises
   (debug_pause_raise has a RAISE in the line's own clauses). The stop is
   after a command, so that the internal routine, which has no command,
   does not stop. The trace output is dropped. */
.debuginput~destination(.in~new(.array~of( -
  'do; x = zz_q; catch novalue; say "caught" condition("C"); end', -
  'do; do; x = zz_q; finally; say "finally"; end; catch novalue; say "caught past finally"; end', -
  'do; call h; catch user boom; say "caught from a routine"; end', -
  'do; call g; catch user boom; say "caught from a return"; end', -
  'do; interpret "raise user boom return 1"; catch user boom; say "caught from an interpret"; end', -
  'say "line" zz_q', '')))
.traceoutput~destination(.quiet~new)
signal on novalue name trapped
call r
say 'back in caller'
exit
trapped: say 'trapped' condition('C')
exit
g: raise user boom return 'gone'
r:
  trace ?c
  address system 'true'
  say 'after the stop'
  trace o
  return
::routine h
  raise user boom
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
