/* m17: r[instr.finally.runs]. */
select
 when 0 then nop
 otherwise say "o"
finally
 say "f"
end
