/* t13: r[instr.throw.propagate]. */
do
 call r
catch c = notready
 say "outer" c~description c~thrown c~propagated
end
exit
r: procedure
 do
  x = linein("/nonexistent/z")
 catch notready
  throw propagate description "cannot read"
 end
