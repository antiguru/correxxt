/* f01: r[instr.finally.runs]. */
loop i = 1 to 3
  do
    if i = 2 then leave i
  finally
    say "inner" i
  end
finally
  say "loop" i
end
say "after" i
