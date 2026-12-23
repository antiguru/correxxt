/* f31: r[instr.finally.static]. */
do
 nop
finally
 signal on syntax
 signal off syntax
 say "ok"
end
