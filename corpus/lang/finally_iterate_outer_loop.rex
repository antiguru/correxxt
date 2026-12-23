/* f02: r[instr.finally.runs]. */
loop i = 1 to 3
  do
    if i = 2 then iterate
    say "body" i
  finally
    say "fin" i
  end
end
