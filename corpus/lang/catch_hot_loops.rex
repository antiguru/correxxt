/* Loops with CATCH clauses run hot enough for the JIT to take a loop without
   them; the results are the same either way (r[instr.catch.ends]). */
n = 0
loop i = 1 to 20000
 n = n + 1
 if i = 19999 then x = 1/0
catch syntax
 say "caught at" i n
end
m = 0
loop i = 1 to 20000
 do
  m = m + i
  if i // 5000 = 0 then y = 1/0
 catch syntax
  m = m - 1
 end
end
say m
loop k = 1 to 20000
 loop i = 1 to 3
  m = m + 1
 catch syntax
 end
end
say m
