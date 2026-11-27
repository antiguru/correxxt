/* c11: r[instr.catch.precedence]. */
do
 signal on syntax
 x = 1/0
catch syntax
 say "catch"
end
x = 1/0
exit
syntax: say "trap" sigl
