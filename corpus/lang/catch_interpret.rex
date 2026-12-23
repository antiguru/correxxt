/* c19: r[instr.catch.covers]. */
do
 interpret "x = 1/0"
catch syntax
 say "c" sigl condition("I")
end
