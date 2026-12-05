/* t57: r[instr.throw.information]. */
do
 throw user x description (.array~of(1,2))
catch c = user x
 say c~description~class c~description~changestr('0a'x, '+')
end
call on user x
raise user x description (.array~new)
say "raised"
exit
x: say "callon" condition("D")~class; return
