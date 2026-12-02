/* g14: r[instr.finally.replace]. */
call ext
say "back" result
exit
::routine ext
 do
  return "r"
 finally
  raise user x
 end
