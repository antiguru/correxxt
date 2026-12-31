/* A condition raised in a FINALLY clause and caught inside it does not
   disturb the condition the clause holds, which the trap it took gets once
   the clauses have run (r[instr.finally.replace]). */
signal on syntax name late
crates = 0
do label outside
  do label inside
    share = 30 / crates
    say "not reached"
  finally
    do
      share = "thirty" + crates
    catch other = syntax
      say "inner clause caught" other~code rc condition("I")
    end
    say "inner clause ends"
  end
  say "not reached"
finally
  do
    throw user leftover description "aside"
  catch other = user leftover
    say "outer clause caught" other~condition other~description
  end
end
say "not reached"
exit
late:
held = condition("O")
say "trapped" held~code rc condition("C") "raised at" held~position "sigl" sigl
