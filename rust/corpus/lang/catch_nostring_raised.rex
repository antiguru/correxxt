/* r[instr.catch.trapped]: an active CATCH naming NOSTRING or ANY counts as a
   NOSTRING trap, in the internal routines its block calls too. */
y = .object~new || "a"
say "unguarded" y
do
  y = .object~new || "a"
  say "not reached"
catch nostring
  say "caught" condition('C') condition('D')
end
say "after" .object~new
do
  interpret 'say "i" .object~new'
catch any
  say "interpret" condition('C')
end
do
  call s
catch nostring
  say "from internal" sigl
end
do
  say .t~new~m
  call ext
catch nostring
  say "not from a method or routine"
end
call on any name ca
do
  say "y" .object~new
catch nostring
  say "before the call trap"
end
exit
ca: say "call trap"; return
s: procedure
  return .object~new "b"
::routine ext
say "ext" .object~new
::class t
::method m
return "m" .object~new
