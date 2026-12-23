/* f09: r[instr.finally.order]. */
do
 do
  x = 1/0
 finally
  say "fin inner"
 end
catch syntax
 say "catch outer"
finally
 say "fin outer"
end
