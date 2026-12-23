/* c14: r[instr.catch.precedence]. */
signal on syntax
do
 call r
 say "back"
catch syntax
 say "catch" sigl
end
exit
r:
 x = 1/0
 return
syntax: say "trap"; exit
