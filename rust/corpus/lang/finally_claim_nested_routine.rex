/* A FINALLY clause holding a condition a SIGNAL ON trap took calls a routine
   whose own block with a FINALLY clause has a condition a trap takes: each
   trap takes its own condition once its clause has run, also where the
   condition left an inner block's FINALLY clause first
   (r[instr.finally.replace]). */
call one
call two
exit
one:
  signal on syntax name t1
  do
    x = 1/0
  finally
    call sub
  end
  return
t1: say 'one trapped' condition('C') rc; return
two:
  signal on syntax name t2
  do
    do
      x = 1/0
    finally
      say 'inner'
    end
  finally
    call sub
  end
  return
t2: say 'two trapped' condition('C') rc; return
sub: signal on novalue name t3
  do; say undefinedvar; finally; nop; end
t3: say 'sub trapped' condition('C'); return
