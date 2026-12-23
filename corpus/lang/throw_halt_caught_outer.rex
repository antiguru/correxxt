/* t43: r[instr.throw.kind]. */
signal on halt
call ext
exit
halt: say "halt trap" condition("O")~thrown
::routine ext
 throw halt
