/* t05: r[instr.throw.information]. */
do
 throw user x
 say "no"
catch c = user x
 say "caught" c~thrown c~propagated sigl
end
