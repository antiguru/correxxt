/* i02: r[instr.catch.trace]. */
trace ?r
do
 x = 1/0
catch syntax
 say "c"
end
say "after"
