/* c20: r[instr.catch.code]. */
e = 42.3
do
 x = 1/0
catch syntax e
 say "e" rc
end
do
 x = 1/0
catch syntax unset, syntax
 say "plain"
end
