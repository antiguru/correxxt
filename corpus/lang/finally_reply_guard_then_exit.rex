/* A REPLY in a block with a FINALLY clause takes the block to the method's
   new activity, and the sender's EXIT afterwards leaves no clause
   (r[instr.finally.not-leaving]). */
o = .t~new
r = o~m
o~wait
say 'got' r
exit 3
::class t
::method wait
::method m
  do
    reply 'v'
  finally
    say 'clause'
  end
