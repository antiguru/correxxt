/* A FINALLY clause holding a condition a SIGNAL ON trap took calls a routine
   whose own block with a FINALLY clause has a condition a trap takes: each
   trap takes its own condition once its clause has run
   (r[instr.finally.replace]). */
signal on syntax name t1
do
  x = 1/0
finally
  call sub
end
exit
t1: say 'trapped' condition('C') rc; exit
sub: signal on novalue name t2
  do; say undefinedvar; finally; nop; end
t2: say 'sub trapped' condition('C'); return
