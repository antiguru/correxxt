/* c05: r[instr.catch.conditions]. */
do
 .object~new~foo
catch nomethod
 say "nm" condition("D")
end
