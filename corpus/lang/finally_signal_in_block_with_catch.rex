/* m14: r[instr.finally.runs]. */
do
 signal there
catch syntax
 nop
finally
 say "f"
end
there: say "there"
