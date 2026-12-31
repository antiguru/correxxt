/* The step and the test of a loop run methods that loop themselves, while
   another loop encloses it. Each loop goes on where it was, whether the inner
   one ends by its bound, by LEAVE or by a condition. */
do o = 1 to 2
  do i = 1 to 3
    say 'in' o i
    if i~isA(.String) then i = .n~new(i)
  end
end
do o = 1 to 2
  do i = .n~new(1) to 3
    say 'second' o i
    if i~value = 2 & o = 1 then leave
  end
end
do o = 1 to 2
  call raised o
end
exit
raised: procedure
  use arg o
  signal on user full
  do j = 1 to 2
    do i = .n~new(1, 2) to 9
      say 'third' o j i
    end
  end
  return
full:
  say 'full' o j i
  return
::class n
::attribute value get
::method init
  expose value most
  use arg value, most = 99
::method string
  expose value
  return value
::method '+'
  expose value most
  use arg by = 0
  do k = 1 to 2
    do 1
      if value + by > most then raise user full
    end
  end
  return .n~new(value + by, most)
::method '>'
  expose value
  use arg other
  do k = 1 to 2; nop; end
  return value > other
