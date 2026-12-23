/* f25: r[instr.finally.dynamic]. */
call r
say "back"
exit
r:
 do
  nop
 finally
  interpret "return"
  say "after interp"
 end
 return
