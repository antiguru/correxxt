/* r[instr.catch.covers]: the report of an untrapped HALT or NOMETHOD that a
   RAISE in an internal routine or an INTERPRET raises is caught by the CATCH
   clauses of the routine's own code around the call, ahead of its traps; the
   blocks of the internal routine or INTERPRET text do not catch it. */
do v = 1 to 5
  do
    call ext v
  catch syntax
    say "caller" v rc
  end
end
call trapped
call own
exit

::routine ext
arg v
do
  select
    when v = 1 then call h
    when v = 2 then call n
    when v = 3 then interpret "raise halt"
    when v = 4 then interpret "do; raise nomethod; catch syntax; say 'inner'; end"
    otherwise call p
  end
catch syntax
  say "ext" v rc
end
return
h: raise halt
n: raise nomethod
p: signal on halt
  .t~new~m
  return
halt: raise propagate

::routine trapped
signal on syntax
do
  call n
catch syntax
  say "not the trap"
end
return
syntax: say "trap" rc sigl
return
n: raise nomethod

::routine own
do
  raise halt
catch syntax
  say "own code" rc
end

::class t
::method m
  raise halt
