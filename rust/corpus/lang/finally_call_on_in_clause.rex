/* f34: r[instr.finally.not-leaving]. */
call on user u
do
 nop
finally
 call ext
 say "fin goes on"
end
say "after"
exit
u: say "callon handler"; return
::routine ext
 raise user u
