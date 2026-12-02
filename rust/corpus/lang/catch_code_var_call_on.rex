/* r[instr.catch.code]: a code variable is compared by its value, also where a
   CALL ON trap for the same condition is on. */
call on error name h
v = 3
do
  "exit 3"
  say "after"
catch error v
  say "caught by its value" rc
end
exit
h: say "call trap"; return
