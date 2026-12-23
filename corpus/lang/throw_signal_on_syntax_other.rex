/* t09: r[instr.throw.propagation]. */
signal on syntax
call ext
exit
syntax: say "syn"
::routine ext
 throw user x
