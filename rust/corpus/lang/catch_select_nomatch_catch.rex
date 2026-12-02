/* m02: r[instr.catch.covers]. */
select
  when 0 then nop
catch notready
  nop
end
