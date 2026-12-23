/* g12: r[instr.finally.not-leaving]. */
call on halt
do
 nop
finally
 call ext
 say "fin continues"
end
say "after"
exit
halt: say "halt callon"; return
::routine ext
 raise halt
