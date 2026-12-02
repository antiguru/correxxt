/* m07: r[instr.catch.conditions]. */
do
 call ext
catch any
 say "any" condition("C")
end
::routine ext
 raise halt
