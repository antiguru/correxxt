/* t45: r[instr.throw.propagation]. */
o = .a~new
do
 o~m
catch c = user fw
 say "caught" c~propagated
end
::class a
::method m
 forward to (.b~new)
::class b
::method m
 throw user fw
