/* s05: r[instr.catch.covers]. */
select
  when 0 then nop
catch syntax 7
  say "caught" condition("O")~code
end
