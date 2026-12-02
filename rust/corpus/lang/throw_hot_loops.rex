/* j01: r[instr.throw.propagation]. */
n = 0
do i = 1 to 3000
  do
    if i // 1000 = 0 then throw user tick description (i"")
    n = n + 1
  catch c = user tick
    say "tick" c~description c~thrown
  end
end
say n
do i = 1 to 2000
  n = n + 1
  if i = 1999 then call ext i
end
::routine ext
  use arg i
  do j = 1 to 3000
    if j = 2999 then throw user deep description ("at" j)
  end
