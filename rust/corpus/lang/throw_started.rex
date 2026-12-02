/* t35: r[instr.throw.threads]. */
m = .t~new~start("m")
m~wait
say m~hasError m~errorCondition~condition m~errorCondition~thrown
do
 x = m~result
catch c = user st
 say "result rethrew" c~thrown c~propagated
end
::class t
::method m
 throw user st
