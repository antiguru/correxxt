/* p05: r[instr.throw.propagate]. */
say "main"
call ext
exit
::routine ext
call on user x
call r
say "back"
exit
r: raise user x return
x: say "handler"
throw propagate
