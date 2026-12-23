/* p07: r[instr.throw.propagate]. */
do
  call ext
catch c = syntax
  say "caught" c~description c~propagated c~position
end
::routine ext
do
  x = 1/0
catch syntax
  call helper
end
exit
helper:
  throw propagate description "from helper"
