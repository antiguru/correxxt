/* t38: r[instr.throw.finally]. */
do
 do
  x = 1/0
 finally
  throw user f
 end
catch c = any
 say "caught" c~condition
end
say f()
exit
f:
 do
  return "res"
 finally
  throw user g
 end
