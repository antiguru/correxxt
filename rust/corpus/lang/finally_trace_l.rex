/* r03: r[instr.finally.trace]. */
trace l
do
 x = 1/0
catch syntax
 nop
finally
 nop
end
