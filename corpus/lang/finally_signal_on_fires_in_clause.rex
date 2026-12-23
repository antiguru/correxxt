/* g06: r[instr.finally.replace]. */
signal on syntax
do
 nop
finally
 x = 1/0
 say "no"
end
exit
syntax: say "trap" sigl
