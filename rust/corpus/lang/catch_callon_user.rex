/* c12: r[instr.catch.precedence]. */
do
 call on user x
 call ext
 say "back"
catch user x
 say "catch"
end
call ext
say "after"
exit
x: say "callon"; return
::routine ext
 raise user x
