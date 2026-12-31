/* v01: r[instr.throw.threads]. */
m = .message~new(.t~new, "m")
do
  m~send
catch c = user snd
  say "caught" m~completed m~hasError c~propagated
end
signal on syntax name s1
say m~errorCondition~condition
s1: say "s1" condition("C")
do
  x = m~result
catch c = user snd
  say "result" c~thrown
catch c = any
  say "any" c~condition
end
m2 = .message~new(.t~new, "m")
m2~start
m2~wait
say "m2 completed" m2~completed "failed" m2~hasError "with" m2~errorCondition~condition
do
  answer = m2~result
  say "m2 answered" answer
catch again = any
  say "m2 threw" again~condition again~thrown again~propagated again~position
end
::class t
::method m
 throw user snd
