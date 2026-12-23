/* r[env.debugging.input.raise]: stopped in an internal routine, a RAISE
   HALT that a line typed at the pause runs ends the program with error 4.1,
   which the main program's trap for HALT does not take, since the RAISE
   ends the main program first. The error's lines reach the trace output,
   which prints only their codes. */
.debuginput~destination(.in~new(.array~of('raise halt', 'say "not run"', '')))
.traceoutput~destination(.sh~new)
signal on halt name caller_halt
call r
say 'not reached'
exit
caller_halt: say 'trapped' condition('C')
exit
r:
  trace ?a
  nop
  say 'not reached either'
  return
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
  if l~strip~word(1) = 'Error' then say 'error' l~strip~word(2)~strip('T', ':')
  return 0
