/* g13: r[instr.finally.replace]. */
signal on syntax
do
 x = 1/0
finally
 signal on novalue
 say zz
end
exit
syntax: say "syn trap" condition("C") rc
exit
novalue: say "nv trap" condition("C") rc
