/* c04: r[instr.catch.trapped]. */
do
 say "a" || .array~new
catch nostring
 say "ns" condition("D")
end
