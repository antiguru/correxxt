/* m03: r[instr.catch.code]. */
code = 42.3
do
 call r
catch syntax code
 say "caught by code" rc
end
exit
r: procedure
 code = 41
 x = 1/0
