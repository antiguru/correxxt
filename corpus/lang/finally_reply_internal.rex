/* g03: r[instr.finally.dynamic]. */
say .t~new~m
::class t
::method m
 do
  nop
 finally
  call r
  say "back"
 end
 return 1
r: reply 2
