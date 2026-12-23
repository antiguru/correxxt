/* f28: r[instr.finally.dynamic]. */
do
 nop
finally
 call r
 say "back"
end
r: say "r"
