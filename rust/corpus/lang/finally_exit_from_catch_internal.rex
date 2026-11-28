/* g11: r[instr.finally.order]. */
call r
say "no"
exit
r:
 do
  x = 1/0
 catch syntax
  exit 4
 finally
  say "fin"
 end
