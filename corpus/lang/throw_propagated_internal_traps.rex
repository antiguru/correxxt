/* q01: r[instr.throw.information]. */
signal on user x
call iq
nop
x: say "q1" condition("O")~propagated sigl
signal on syntax name s2
call iq2
nop
s2: say "q2" condition("O")~propagated sigl
do
  call iq3
catch c = user x
  say "q3" c~propagated sigl
end
do
  call iq4
catch c = syntax
  say "q4" c~propagated sigl
end
do
  call iq5
catch c = syntax
  say "q5" c~propagated sigl
end
nop
iq: procedure
  signal off user x
  throw user x
iq2: procedure
  signal off syntax
  x = 1/0
iq3: procedure
  signal off user x
  throw user x
iq4: procedure
  signal off syntax
  x = 1/0
iq5: procedure
  call iq4
