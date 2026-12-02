/* r01: r[instr.catch.trace]. */
trace r
loop i = 1 to 2
 say i
catch syntax
 say "c"
end
do
 x = 1/0
catch notready
 nop
catch c = syntax
 say "caught"
end
