/* g16: r[instr.finally.dynamic]. */
loop i = 1 to 2
 do
  nop
 finally
  call r
  say "back"
 end
end
say "after"
exit
r: raise user x
