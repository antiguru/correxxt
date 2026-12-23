/* c09: r[instr.catch.covers]. */
do
 call ext
 say "back"
catch user x
 say "ux" condition("D") sigl
end
exit
::routine ext
 raise user x description "dd"
