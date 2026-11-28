/* f06: r[instr.finally.runs]. */
do
 do
  signal lab
 finally
  say "fin inner"
 end
finally
 say "fin outer"
end
lab: say "lab"
