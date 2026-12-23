/* f40: r[instr.finally.runs]. */
loop i = 1 to 2
 say "b" i
finally
 say "f" i
end
