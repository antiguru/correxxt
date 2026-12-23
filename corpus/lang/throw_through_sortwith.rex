/* t60: r[instr.throw.propagation]. */
a = .array~of(3,1,2)
do
 a~sortWith(.cmp~new)
catch c = user cmp
 say "caught" c~propagated sigl
end
::class cmp
::method compare
 throw user cmp
