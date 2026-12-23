/* r[instr.catch.covers]: an untrapped HALT or NOMETHOD that leaves a routine or
   method is caught by the caller's CATCH HALT or CATCH NOMETHOD under its own
   name, listed after a CATCH SYNTAX or not; with no such clause, a CATCH SYNTAX
   gets it as SYNTAX 4 or 97. */
do v = 1 to 4
  do
    call ext v
  catch halt
    say "caller halt" v condition('C') condition('D')
  catch syntax
    say "caller syntax" v rc
  end
end
do
  call ext 5
catch syntax
  say "syntax first listed" rc
catch halt
  say "halt second listed"
end
exit
::routine ext
arg v
do
  if v = 1 then call a
  if v = 2 then call b
  if v = 3 then .t~new~m
  if v = 4 then call c
  if v = 5 then call a
catch notready
  nop
end
return
a: raise halt
b: raise halt description "dd"
c: raise nomethod
::class t
::method m
raise halt
