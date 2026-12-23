/* p03: r[instr.throw.propagate]. */
do
  call ext
catch c = user x
  say c~propagated c~thrown c~description c~position
  say c~traceback~items
end
::routine ext
signal on user x
throw user x description "d1"
x:
say "in handler" condition("O")~propagated
throw propagate
