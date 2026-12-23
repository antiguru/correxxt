/* t16: r[instr.raise.propagate.thrown]. */
do
 call r
catch c = user x
 say "outer" c~thrown c~propagated
end
exit
::routine r
 do
  call r2
 catch user x
  raise propagate
 end
::routine r2
 throw user x
