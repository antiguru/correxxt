/* The trap a condition takes on its way out of nested blocks with FINALLY
   clauses is the one that took it first, though another trap would take it
   once that one is off (r[instr.finally.replace]). */
signal on syntax name syntaxTrap
signal on any name anyTrap
do
  do
    x = 1/0
  finally
    say 'inner'
  end
finally
  say 'outer'
end
exit
syntaxTrap: say 'syntax trap' condition('o')~code; exit
anyTrap: say 'any trap' condition('o')~code; exit
