/* f48: r[instr.finally.replace]. */
do
 nop
finally
 do
  x = 1/0
 catch syntax
  say "inner catch"
 finally
  say "inner fin"
 end
end
