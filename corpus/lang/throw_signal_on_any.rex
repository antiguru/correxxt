/* t10: r[instr.throw.propagation]. */
signal on any
call ext
exit
any: say "any" condition("C")
::routine ext
 throw user x
