/* p06: r[instr.throw.propagate]. */
say "start"
call ext
exit
::routine ext
signal on syntax name h
x = 1/0
exit
h: call helper
say "not here"
exit
helper:
  say "helper" condition("C")
  throw propagate description "from helper"
