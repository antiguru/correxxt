/* c04: r[instr.catch.trapped]. */
do
 say "a" || .directory~new
catch nostring
 say "ns" condition("D")
end
