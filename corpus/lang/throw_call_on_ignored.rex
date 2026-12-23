/* t08: r[instr.throw.propagation]. */
call on user x
call ext
say "after"
exit
x: say "callon"; return
::routine ext
 throw user x
