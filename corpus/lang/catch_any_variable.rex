/* s02: r[instr.catch.variable]. */
do
  raise user foo description "d" additional "a"
catch c = any
  say c~condition c~description c~additional c~instruction condition("I") condition("C")
end
