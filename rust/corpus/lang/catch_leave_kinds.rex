/* r[instr.catch.covers]: an untrapped HALT that leaves an external routine
   or a method, whatever the routine's own code does, reaches the caller's CATCH
   HALT listed after a CATCH SYNTAX. */
do v = 1 to 4
  do
    select
      when v = 1 then x = ext()
      when v = 2 then .t~new~m
      when v = 3 then .t~new~m2
      otherwise x = .t~new~m3
    end
  catch syntax
    say "caller syntax" v rc
  catch halt
    say "caller halt" v condition('C')
  end
end
exit
::routine ext
call r
return 1
r: raise halt
::class t
::method m
call r
r: raise halt
::method m2
raise halt
::method m3
call on halt
call r
return 1
r: raise halt
halt: say "m3 call trap"; return
