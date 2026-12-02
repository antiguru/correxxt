/* r[instr.throw.number]: a value that names 33.904 or 98.941 is thrown as named. */
do
  throw syntax 98.941 array('x')
catch c = syntax
  say c~code c~thrown c~additional[1]
end
do
  throw syntax 33.904
catch c = syntax
  say c~code c~thrown
end
