/* i01: r[instr.finally.dynamic]. */
trace ?r
do
 x = 1
finally
 say "f1"
 say "f2"
end
say "after"
