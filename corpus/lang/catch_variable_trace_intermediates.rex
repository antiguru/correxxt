/* d2: the CATCH variable traced as an assignment under TRACE I
   (r[instr.catch.trace]). */
trace i
do
 x = 1/0
catch c = syntax
 say "c" sigl
end
