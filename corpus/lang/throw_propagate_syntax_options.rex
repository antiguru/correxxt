/* t47: r[instr.throw.propagate]. */
do
 do
  x = 1/0
 catch syntax
  throw propagate description "dd" additional ("Z")
 end
catch c = syntax
 say c~code c~description c~message c~thrown
end
