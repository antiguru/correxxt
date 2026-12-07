/* c15: r[instr.catch.covers]. */
do
 x = 1/0
catch syntax
 say "c1"
 y = 1/0
catch syntax 42
 say "c2"
end
