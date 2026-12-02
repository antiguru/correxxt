/* f33: r[instr.finally.order]. */
say f()
exit
f:
 v = 1
 do
  return v
 finally
  v = 2
  say "fin" v
 end
