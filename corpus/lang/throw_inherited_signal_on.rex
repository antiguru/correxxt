/* t06: r[instr.throw.information]. */
signal on user x
call r
exit
r: procedure
 throw user x description "d"
x: say "trap" sigl condition("I") condition("D") condition("O")~thrown condition("O")~propagated
