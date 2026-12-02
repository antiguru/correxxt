/* c10: r[instr.catch.precedence]. */
signal on syntax
do
 x = 1/0
catch syntax
 say "catch"
end
x = 1/0
exit
syntax: say "trap" sigl
