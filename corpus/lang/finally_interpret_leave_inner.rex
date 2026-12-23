/* g05: r[instr.finally.dynamic]. */
do
 nop
finally
 interpret "do label q; leave q; end"
 say "ok"
end
