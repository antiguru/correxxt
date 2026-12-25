/* PARSE, the shapes rexxcps uses: a positional pattern, a variable pattern,
   and PARSE VAR with several targets. exec_parse is 6.8% of rexxcps' profile
   and no bench program exercises it at all. */
p0 = 'k'
total = 0
n = 200000
do i = 1 to n
  parse value 'Tin Cup' with v1 +5 v2 .
  rc = 'Soup in my largest kettle bubbles'; parse var rc p1 (p0) p5
  rc = 'in my largest kettle bubbles Soup'; parse var rc p2 (p0) p6
  parse value 'alpha beta gamma delta' with a1 a2 a3 a4
  total = total + length(v1) + length(p1) + length(a3)
end
say total
