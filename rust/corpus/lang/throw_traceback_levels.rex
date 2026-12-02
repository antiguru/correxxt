/* t46: r[instr.throw.untrapped]. */
call r 1
exit
r: procedure
 arg n
 if n < 3 then call r n+1
 else throw user deep description "deep"
