/* f45: r[instr.finally.runs]. */
say .t~new~m
say "after"
::class t
::method m
 do
  exit "x"
 finally
  say "fin"
 end
