/* p02: r[instr.throw.propagate]. */
call on user x
call r
say "back"
exit
r: raise user x return
x: say "handler"
throw propagate
