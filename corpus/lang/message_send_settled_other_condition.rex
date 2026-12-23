/* A condition that another activation traps, or that the sender's own FINALLY
   clause catches, does not change a failed send: it was settled before. */
m = .message~new(.t~new, 'bad'); m~notify(.n~new)
do
  call f m
catch syntax
  say 'caught' m~completed m~hasError m~errorCondition~code
end
m = .message~new(.t~new, 'bad'); m~notify(.n~new)
do
  call g m
catch syntax
  say 'caught g' m~completed m~hasError m~errorCondition~code
end
exit
f: use arg m
do
  m~send
finally
  call r
  say 'f-fin' m~completed m~hasError
end
return
g: use arg m
do
  m~send
finally
  do
    x = 'a' + 1
  catch syntax
    say 'g-fin caught' m~completed m~hasError
  end
  say 'g-fin' m~completed m~hasError
end
return
r: procedure
  signal on syntax name rr
  x = 'a' + 1
rr: say 'r trapped'
  return
::class t
::method bad
  x = 1/0
::class n inherit MessageNotification
::method messageComplete
  say "notified" arg(1)~hasError arg(1)~completed arg(1)~errorCondition~code
