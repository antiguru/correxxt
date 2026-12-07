/* r06: r[instr.finally.trace]. */
trace r
say f()
exit
f:
 do
  return 1+1
 finally
  say "fin"
 end
