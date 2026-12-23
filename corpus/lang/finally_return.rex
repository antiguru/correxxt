/* f04: r[instr.finally.runs]. */
say f()
exit
f: procedure
 do
  return g()
 finally
  say "fin"
 end
g: say "g"; return "res"
