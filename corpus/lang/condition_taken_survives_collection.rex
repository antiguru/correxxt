/* What a level that takes a condition goes on with outlives a collection: the
   condition object, `RC`, the value a handler exits with and the error one
   fails with. */
call on user u name h
do i = 1 to 3
  do
    x = f(i) + 1/0
  catch syntax
    call churn
    say 'returned' condition('o')~code condition('o')~condition rc
  end
end
signal on syntax name trapped
x = 1/0
trapped:
call churn
say 'trapped' condition('o')~code condition('o')~message rc
x = f(4)
say 'after the handler' condition('o')~code condition('o')~message rc
say 'exit' .routine~new('r', .resources~exits)~call
.routine~new('r', .resources~fails)~call
exit

f: raise user u description ('d' || arg(1)) additional (.array~of('a' || arg(1))) return 1

h:
  call churn
  say 'handler' condition('d') condition('a')[1]
  return

churn: procedure
  do j = 1 to 50
    s.j = .array~of(copies('x', j), j)
  end
  return

::resource exits
call on user u name h
do
  x = f() + 1/0
catch syntax
  say 'not reached'
finally
  do j = 1 to 50
    s.j = .array~of(copies('x', j), j)
  end
  say 'finally'
end
f: raise user u return 1
h: exit 'value' || random(7, 7)
::END

::resource fails
call on user u name h
do
  do
    x = f() + 1/0
  catch syntax
    say 'not reached'
  finally
    do j = 1 to 50
      s.j = .array~of(copies('x', j), j)
    end
    say 'finally'
  end
catch syntax
  say 'failed' condition('o')~code condition('o')~additional[1] rc
end
exit
f: raise user u return 1
h: y = 1 + ('a' || random(7, 7))
return
::END
