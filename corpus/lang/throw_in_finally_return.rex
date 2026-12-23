/* u05: r[instr.throw.finally]. */
say f()
exit
f:
  do
    return "res"
  finally
    say "fin"
    throw user g description "in finally"
  end
