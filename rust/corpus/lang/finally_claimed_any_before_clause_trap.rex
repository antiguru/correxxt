/* The ANY trap that took a condition on its way out of a block takes it once
   the FINALLY clause has run, though the clause set a trap for the
   condition's own name (r[instr.finally.replace]). */
signal on any name anyT
do
  x = 1/0
finally
  signal on syntax name synT
end
exit
anyT: say 'any' condition('C') sigl; exit
synT: say 'syn'; exit
