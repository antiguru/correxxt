/* m05: r[instr.catch.inside]. */
loop i = 1 to 2
 select
  when 1/0 then nop
 catch syntax
  leave
 end
 say "no"
end
say "after" i
