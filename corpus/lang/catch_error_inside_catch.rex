/* m13: r[instr.catch.inside]. */
do
 do
  x = 1/0
 catch syntax
  x = 1/0
 end
catch syntax
 say "outer caught" sigl
end
