/* m09: r[instr.catch.trace]. */
trace r
do
 x = 1/0
catch c = syntax
 say c~code
end
