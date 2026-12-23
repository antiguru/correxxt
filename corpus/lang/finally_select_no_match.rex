/* s06: r[instr.finally.runs]. */
select
  when 0 then nop
finally
  say "fin"
end
say "notreached"
