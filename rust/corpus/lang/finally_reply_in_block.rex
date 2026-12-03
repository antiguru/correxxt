/* f43: r[instr.finally.not-leaving]. The rest of the block waits until the
   caller has shown the reply. */
shown = .EventSemaphore~new
s = .t~new~m(shown)
say "got" s
shown~post
call syssleep 0.3
::class t
::method m
 use arg shown
 do
  reply "early"
  shown~wait
  say "after reply"
 finally
  say "fin"
 end
