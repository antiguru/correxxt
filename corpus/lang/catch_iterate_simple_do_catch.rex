/* m06: r[instr.catch.inside]. */
loop i = 1 to 2
 do
  x = 1/0
 catch syntax
  iterate
 end
 say "no"
end
say "after" i
