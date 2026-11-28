/* f42: r[instr.finally.runs]. */
select case 1/0
 when 1 then nop
finally
 say "fin"
end
