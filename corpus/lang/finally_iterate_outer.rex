/* f39: r[instr.finally.runs]. */
loop label o i = 1 to 2
 loop j = 1 to 2
  do
   if j = 1 then iterate o
  finally
   say "fin" i j
  end
 end
end
