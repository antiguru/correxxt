/* p04: r[instr.throw.propagate]. */
do
  call ext
catch c = syntax
  say c~propagated c~thrown c~description c~position c~code
  say c~traceback~items
end
::routine ext
do
  say 1/0
catch syntax
  throw propagate description "dd"
end
