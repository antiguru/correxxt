/* m12: r[instr.throw.untrapped]. */
interpret "call r"
exit
r: throw user it
