/* t44: r[instr.throw.propagation]. */
signal on user snd
m = .message~new(.t~new, "m")
m~send
say "not reached"
exit
snd: say "trapped" sigl condition("O")~thrown condition("O")~propagated m~hasError
::class t
::method m
 throw user snd
