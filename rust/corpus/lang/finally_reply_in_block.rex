/* f43: r[instr.finally.not-leaving]. */
s = .t~new~m
say "got" s
call syssleep 0.3
::class t
::method m
 do
  reply "early"
  call syssleep 0.1
  say "after reply"
 finally
  say "fin"
 end
