/* r[env.debugging.input.raise]: the SYNTAX error that an untrapped HALT or
   NOMETHOD of a RAISE in a line typed at a pause becomes is an error of the
   line where it is raised in the code that is stopped: it is shown at the
   pause, and the pause goes on. That holds stopped in the program, in a
   routine and in a method, for a RAISE in the line's own clauses, in an
   INTERPRET in the line and in an internal routine that the line calls, and
   for the error of a routine that the line calls. Stopped in an internal
   routine, a RAISE without RETURN ends it, and the CATCH clause of its
   caller takes the error; the error of a routine that the line calls is
   still an error of the line. A line that calls a routine turns tracing off
   first, so that the routine does not stop (ooRexx stops in it, interrexx
   does not). The trace output prints only the codes of the error lines. */
.traceoutput~destination(.sh~new)
say 'caller of inner'
.debuginput~destination(.in~new(.array~of('raise nomethod')))
do
  call inner
catch syntax
  say 'caller caught' rc
end
.debuginput~destination(.in~new(.array~of('trace off; call ext')))
call inner2
.debuginput~destination(.in~new(.array~of('raise halt', "interpret 'raise nomethod'", 'trace off; call r')))
trace ?a
nop
say 'program goes on'
.debuginput~destination(.in~new(.array~of('raise nomethod', 'trace off; call ext')))
say 'routine returned' rt()
.debuginput~destination(.in~new(.array~of("interpret 'raise halt'", 'trace off; call r')))
say 'method returned' .o~new~m
say 'end'
exit
inner:
  trace ?a
  nop
  say 'inner not done'
  return
inner2:
  trace ?a
  nop
  say 'inner2 goes on'
  return
r: raise halt
::routine rt
  trace ?a
  nop
  trace off
  return 1
::routine ext
  call r
  say 'ext not done'
  return
r: raise halt
::class o
::method m
  trace ?a
  nop
  trace off
  return 2
r: raise halt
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
::class sh
::method lineout
  use arg l
  l = '' || l
  if l~strip~left(3) = '+++' then do k = 2 to l~words
    if l~word(k)~right(1) = ':' then do
      say 'error' l~word(k)~strip('T', ':')
      leave
    end
  end
  return 0
