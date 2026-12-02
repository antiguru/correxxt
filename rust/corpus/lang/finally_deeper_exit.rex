/* g10: r[instr.finally.dynamic]. */
do
 nop
finally
 call r
end
exit
r: call q
 return
q: exit
