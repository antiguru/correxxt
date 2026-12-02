/* m15: r[instr.finally.order]. */
do
 do
  exit 7
 finally
  say "f1"
 end
finally
 say "f2"
end
