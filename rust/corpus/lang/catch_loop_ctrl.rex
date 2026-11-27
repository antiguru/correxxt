/* c16: r[instr.catch.ends]. */
do i = 1 to 1/0
 say i
catch syntax
 say "c" i
end
loop j = 1 to 5
 if j = 3 then x = 1/0
catch syntax
 say "j" j
end
