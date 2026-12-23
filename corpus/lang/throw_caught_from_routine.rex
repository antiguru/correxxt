/* t04: r[instr.throw.information]. */
do
 call loadConfig "x"
catch c = user badConfig
 say "Bad:" c~description c~thrown c~propagated condition("I") sigl
end
exit
::routine loadConfig
 use arg name
 call parseLine "abc"
::routine parseLine
 use arg line
 if pos("=", line) = 0 then
  throw user badConfig description ("no = in" line)
