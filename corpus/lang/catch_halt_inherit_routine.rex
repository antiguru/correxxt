/* c23: r[instr.catch.precedence]. */
do
 call r
catch syntax
 say "c" sigl rc
end
exit
r: procedure
 x = 1/0
