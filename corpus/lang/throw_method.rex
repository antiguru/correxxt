/* t34: r[instr.throw.information]. */
o = .t~new
do
 o~m
catch c = user m
 say "c" sigl c~propagated c~position
end
::class t
::method m
 call r
::routine r
 throw user m
