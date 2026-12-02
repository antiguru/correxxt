/* c07: r[instr.catch.conditions]. */
do
 x = linein("/nonexistent/file")
 say "read" x
catch notready
 say "nr" condition("D")
end
