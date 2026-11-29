/* u06: r[instr.throw.syntax]. */
signal on syntax
call r
say "not here"
exit
syntax: say "trapped" condition("O")~thrown condition("O")~code sigl condition("O")~propagated
throw syntax 98.999
exit
r: procedure
  throw syntax 40.1 array ("Q")
