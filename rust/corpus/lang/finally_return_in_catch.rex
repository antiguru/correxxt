/* f47: r[instr.finally.runs]. */
say f()
exit
f:
 do
  x = 1/0
 catch syntax
  return "c"
 finally
  say "fin"
 end
