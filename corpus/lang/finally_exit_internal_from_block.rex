/* f44: r[instr.finally.order]. */
call r
exit
r:
 do
  call q
 finally
  say "fin r"
 end
q: exit 1
