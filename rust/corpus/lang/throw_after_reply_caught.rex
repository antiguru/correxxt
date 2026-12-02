/* t37: r[instr.throw.threads]. */
say .t~new~m
::class t
::method m
 reply "r"
 do
  throw user ar
 catch user ar
  say "caught after reply"
 end
