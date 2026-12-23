/* c21: r[instr.catch.code]. */
address system
do
 "exit 4"
catch error 4.0
 say "4.0"
catch error 4
 say "4"
end
