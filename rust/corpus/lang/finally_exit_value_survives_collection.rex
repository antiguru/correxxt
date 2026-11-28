/* The value of an EXIT that leaves a block through a function call lives
   while the FINALLY clause allocates (r[instr.finally.resume]). */
do
  say f()
finally
  t = .array~new
  do k = 1 to 50
    t~append(.array~of(k, copies('z', k)))
  end
  say 'clause' t~items
end
exit
f: exit copies('0', 40) || 7
