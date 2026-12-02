/* t61: r[instr.throw.propagation]. */
r = .routine~new("r", "throw user ro")
do
 r~call
catch user ro
 say "caught ~call"
end
do
 x = .array~of(1)~each(r)
catch user ro
 say "caught each?"
end
