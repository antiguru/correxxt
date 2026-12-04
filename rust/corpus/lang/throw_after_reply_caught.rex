/* t37: r[instr.throw.threads]. The continuation stores its line, and the
   caller reads it through a guarded method, which waits until the
   continuation has ended. */
o = .t~new
say o~m
say o~done
::class t
::method m
 expose late
 reply "r"
 do
  throw user ar
 catch user ar
  late = "caught after reply"
 end
::method done
 expose late
 return late
