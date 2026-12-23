/* A condition thrown in an argument's MAKESTRING that a native routine asks
   for crosses the routine: r[instr.throw.propagation]. */
do
  say TestCstringArg(.Thrower~new)
catch c = user mk
  say "catch" c~description c~position c~thrown c~traceback~items
end
signal on user mk name s
say TestStringArg(.Thrower~new)
s:
c = condition("O")
say "signal" c~description c~position c~thrown c~traceback~items sigl
exit
::routine TestCstringArg EXTERNAL "LIBRARY orxfunction TestCstringArg"
::routine TestStringArg EXTERNAL "LIBRARY orxfunction"
::class Thrower
::method makestring
  throw user mk description "in makestring"
