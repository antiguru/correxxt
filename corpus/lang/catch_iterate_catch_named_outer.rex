/* m19: r[instr.catch.inside]. */
loop label o i = 1 to 2
 loop j = 1 to 2
  x = 1/0
 catch syntax
  iterate o
 end
 say "no"
end
say "end" i
