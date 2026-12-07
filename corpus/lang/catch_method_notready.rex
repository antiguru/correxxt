/* c18: r[instr.catch.covers]. */
o = .t~new
do
 o~m
 say "back"
catch notready
 say "caught"
end
say "after"
::class t
::method m
 x = linein("/nonexistent")
 say "m done"
