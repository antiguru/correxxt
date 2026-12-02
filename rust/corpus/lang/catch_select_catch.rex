/* s03: r[instr.catch.covers]. */
select
  when 1/0 then say "x"
  otherwise say "o"
catch syntax
  say "caught" rc condition("O")~code
end
