/* f27: r[instr.finally.dynamic]. */
do
 nop
finally
 call r
 say "back" result
end
exit
r: return 2
