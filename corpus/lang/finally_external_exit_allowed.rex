/* f29: r[instr.finally.dynamic]. */
do
 nop
finally
 call ext
 say "back" result
end
::routine ext
 exit 5
