/* f24: r[instr.finally.not-leaving]. */
say .t~new~m
::class t
::method m
 do
  forward continue to (self) message "n"
  return result "!"
 finally
  say "fin"
 end
::method n
 return "n"
