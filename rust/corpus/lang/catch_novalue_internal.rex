/* m04: r[instr.catch.trapped]. */
do
 call r
catch novalue
 say "nv" condition("D") sigl
end
exit
r: procedure
 say zz
