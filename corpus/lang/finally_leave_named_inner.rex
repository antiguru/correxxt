/* f49: r[instr.finally.static]. */
do
 nop
finally
 do label q
  leave q
  say "no"
 end
 say "ok"
end
