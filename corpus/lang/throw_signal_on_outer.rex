/* t07: r[instr.throw.propagation]. */
signal on user x
call ext
exit
x: say "trap" sigl condition("I") condition("O")~thrown condition("O")~propagated
::routine ext
 throw user x
