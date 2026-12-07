/* f38: r[instr.finally.information]. */
do
 do
  x = 1/0
 catch syntax
  say "c1"
  y = "a" + 1
 finally
  say "fin inner" condition("O")~code
 end
catch syntax
 say "c2" condition("O")~code
end
