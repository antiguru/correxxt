/* s04: r[instr.catch.covers]. */
select case 1/0
  when 1 then say "x"
catch syntax
  say "caught" rc
end
