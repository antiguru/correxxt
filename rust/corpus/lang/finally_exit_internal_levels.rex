/* f05: r[instr.finally.order]. */
call r
say "notreached"
exit
r:
 do
  call r2
 finally
  say "fin r"
 end
r2:
 do
  exit 3
 finally
  say "fin r2"
 end
