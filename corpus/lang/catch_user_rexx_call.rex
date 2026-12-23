/* c08: r[instr.catch.covers]. */
do
 call r
 say "back"
catch user x
 say "ux" condition("D") sigl
end
exit
r: raise user x description "dd"
