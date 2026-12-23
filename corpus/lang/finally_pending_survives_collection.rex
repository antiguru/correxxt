/* A value a RETURN leaves a block with, and a condition that leaves a
   block with the objects its RAISE named, survive collections run while
   the FINALLY clause allocates (r[instr.finally.resume]). */
a = f()
say a~items a[2]~items a[3]
signal on user x name trapped
do
  call ext
finally
  t = .table~new
  do k = 1 to 50
    t[k] = .array~of(k, copies('x', k))
  end
  say 'clause' t~items
end
say 'not reached'
exit
trapped:
  o = condition('o')
  say condition('c') o~additional~items o~additional[2]~items o~description~changestr('0a'x, '+')
  exit
f:
  do
    return .array~of('one', .array~of(1, 2, 3), 'three')
  finally
    junk = .array~new
    do k = 1 to 50
      junk~append(.array~of(k, copies('y', k)))
    end
  end
::routine ext
  raise user x additional (.array~of('a', .array~of(1, 2))) description (.array~of('d1', 'd2'))
