/* r07: r[instr.finally.trace]. */
trace r
loop i = 1 to 3
 if i = 2 then leave
finally
 say "f"
end
