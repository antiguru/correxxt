/* u03: r[instr.throw.information]. */
do
  call a
catch c = user x
  say "catch after signal handler" c~instruction condition('I') c~propagated
end
call b
say "end"
exit
a: procedure
  signal on user x
  throw user x
x: throw propagate
b: procedure
  signal on user y name hy
  call b2
  return
hy: say "signal after catch" condition('I') condition('O')~instruction condition('O')~propagated
  return
b2: procedure
  do
    throw user y
  catch user y
    throw propagate
  end
