/* m21: r[instr.catch.inside]. */
select label s
 when 1/0 then nop
catch syntax
 leave s
end
