/* g04: r[instr.finally.dynamic]. */
loop i = 1 to 2
 do
  nop
 finally
  interpret "leave"
  say "after"
 end
end
