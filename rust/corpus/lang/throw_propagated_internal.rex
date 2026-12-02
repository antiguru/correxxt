/* t67: r[instr.throw.information]. */
do
 call r
catch c = syntax
 say "syntax internal" c~propagated sigl
end
do
 call r2
catch c = user x
 say "thrown internal" c~propagated sigl
end
exit
r: procedure
 x = 1/0
r2: procedure
 throw user x
