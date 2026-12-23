/* f36: r[instr.finally.replace]. */
do
 do
  x = 1/0
 finally
  y = "a" + 1
 end
catch syntax
 say "caught" condition("O")~code
end
