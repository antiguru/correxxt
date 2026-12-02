/* m16: r[instr.finally.runs]. */
o = .t~new
say o~m
::class t
::method m
 expose v
 do
  v = 1
  return v
 finally
  say "fin"
 end
