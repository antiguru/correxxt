/* A trap set in a FINALLY clause takes a condition raised in a block inside
   the clause once that block's own FINALLY clause has run; the trap the
   held condition took stays off (r[instr.finally.replace]). */
signal on syntax name first
do
  x = 1/0
finally
  signal on syntax name second
  do
    y = 'a' + 1
  finally
    say 'inner clause'
  end
  say 'not reached'
end
exit
first: say 'first'; exit
second: say 'second' condition('o')~code sigl; exit
