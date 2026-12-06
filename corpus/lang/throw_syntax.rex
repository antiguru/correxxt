/* t11: r[instr.throw.syntax]. */
do
 throw syntax 40.1 additional ("F")
catch c = syntax
 say c~code c~message c~thrown
end
throw syntax 42.3
