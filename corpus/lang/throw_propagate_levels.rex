/* p01: r[instr.throw.propagate]. */
do
  do
    call ext
  catch c1 = syntax
    say "inner" c1~propagated c1~thrown
    throw propagate
  end
catch c = syntax
  say "outer" c~propagated c~thrown c~instruction c~position
end
do
  do
    call r
  catch c1 = user x
    say "inner2" c1~propagated c1~thrown
    throw propagate
  end
catch c = user x
  say "outer2" c~propagated c~thrown c~instruction c~position
end
call ext2
exit
r: procedure
  throw user x
::routine ext
  x = 1/0
::routine ext2
  do
    call r3
  catch user y
    throw propagate description "new"
  end
::routine r3
  throw user y description "old"
