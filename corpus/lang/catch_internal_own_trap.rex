/* c13: r[instr.catch.precedence]. */
do
 call r
 say "back"
catch syntax
 say "catch"
end
exit
r: signal on syntax
 x = 1/0
 return
syntax: say "rtrap"; return
