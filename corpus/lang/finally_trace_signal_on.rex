/* r08: r[instr.finally.trace]. */
trace r
signal on syntax
do
 x = 1/0
finally
 say "f"
end
syntax: say "s"
