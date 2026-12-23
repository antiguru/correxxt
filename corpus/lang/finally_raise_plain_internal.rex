/* g01: r[instr.finally.dynamic]. */
do
 nop
finally
 call r
 say "back"
end
exit
r: raise user x
