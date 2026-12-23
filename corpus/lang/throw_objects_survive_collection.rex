/* A thrown condition's objects live while it crosses levels, FINALLY clauses
   and an activity: r[instr.throw.propagation], r[instr.throw.threads]. */
m = .t~new~start("deep", 3)
m~wait
c = m~errorCondition
say c~condition c~additional~items c~additional[2]~class c~description~changestr('0a'x, '+')
do
 x = m~result
catch c2 = user deep
 say c2~additional[1] c2~description~left(1) c2~thrown c2~propagated
end
do
 call r 3
catch c3 = user deep
 say c3~additional~items c3~description~changestr('0a'x, '+') c3~thrown
end
::class t
::method deep
 use arg n
 call r n
::routine r
 use arg n
 if n > 0 then do
  call r n - 1
 finally
  a = .array~new(100)
  a[1] = copies("z", 50)
 end
 else throw user deep description (.array~of("d", "e")) array ("x" || n, .array~new)
