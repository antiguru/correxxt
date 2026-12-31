/* m21: r[instr.catch.inside]. */
signal on syntax name refused
select label menu
  when 12 / 0 = 3 then say "not reached"
  otherwise say "not reached"
catch syntax
  say "in the clause"
  leave menu
end
say "not reached"
refused:
say condition("O")~code "at" sigl
