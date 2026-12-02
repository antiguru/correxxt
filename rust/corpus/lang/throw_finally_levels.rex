/* u01: r[instr.throw.propagation]. */
say f()
exit
f: procedure
  do
    call g
  finally
    say "f finally"
  end
  return "nope"
g: procedure
  do i = 1 to 3
    do
      if i = 2 then call ext
    finally
      say "g inner finally" i
    end
  finally
    say "g loop finally" i
  end
::routine ext
  do
    throw user boom description "bang" array (1, "two")
  finally
    say "ext finally"
  end
