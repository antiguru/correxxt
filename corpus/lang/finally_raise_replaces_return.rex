/* f10: r[instr.finally.replace]. */
say "weighed" weigh("a cup")
signal on user spilled
say "poured" pour(3)
say "not reached"
spilled:
say condition("C") "from line" condition("O")~position":" condition("D")
exit
weigh: procedure
  parse arg load
  signal on syntax name unreadable
  do
    return 250
  finally
    say "cleaning the scale"
    grams = load / 4
    say "not reached"
  end
unreadable:
  return "nothing, for error" condition("O")~code
::routine pour
  do
    return arg(1) * 2 "cups"
  finally
    say "putting the jug down"
    raise user spilled description "the jug tipped over"
  end
