/* u02: r[instr.throw.information]. */
call on any
signal on novalue name nv
do
  call r
catch c = user x
  say "caught" condition("I") condition("D") c~additional~items c~additional[2] c~rc
end
do
  call r2
catch c = error 7
  say "err" rc condition("C") c~rc c~description
end
do
  call r3
catch c = halt
  say "halt" c~thrown condition("I")
end
call r4
say "after r4"
exit
r: procedure
  throw user x description "dx" array (1, "b")
r2: procedure
  throw error 7 description "seven"
r3: procedure
  throw halt
r4: procedure
  throw novalue description "nv"
nv: say "nv trapped" sigl condition("O")~thrown condition("O")~propagated
  exit
any: say "callon any" condition("C"); return
