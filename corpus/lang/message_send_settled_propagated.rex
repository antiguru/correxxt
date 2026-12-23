/* A failed send that THROW PROPAGATE ended is settled with the condition
   object THROW PROPAGATE passed on, which keeps the position of the THROW;
   a condition RESULT raises again is positioned where RESULT raised it. */
o = .t~new
do
  o~m
catch c = user x
  call show 'direct', c
end
m = .message~new(o, 'm')
do
  m~send
catch c = user x
  call show 'catch', c
  call show 'catch errorCondition', m~errorCondition
end
m = .message~new(o, 'm')
do
  call viaFinally m
catch c = user x
  call show 'finally', c
  call show 'finally errorCondition', m~errorCondition
end
m = .message~new(o, 'm')
call viaSignal m
call show 'signal', .local~signalled
call show 'signal errorCondition', m~errorCondition
m = .message~new(o, 'm')
do
  call sender m
catch c = user x
  call show 'unhandled', c
  call show 'unhandled errorCondition', m~errorCondition
end
inner = .message~new(o, 'm')
do
  inner~send
catch user x
end
outer = .message~new(o, 'r', 'I', inner)
do
  outer~send
catch c = user x
  call show 'result', c
  call show 'result errorCondition', outer~errorCondition
end
exit

viaFinally:
  use arg m
  do
    m~send
  finally
    say 'finally clause' m~hasError
  end
  return

viaSignal:
  use arg m
  signal on user x name signalled
  m~send
  say 'not reached'
  return
signalled:
  .local~signalled = condition('O')
  return

sender: procedure
  use arg m
  do
    m~send
  finally
    say 'sender clause' (m~errorCondition == .nil)
  end
  return

show: procedure
  use arg tag, c
  say tag': position' c~position 'propagated' c~propagated,
    'instruction' c~instruction 'description' c~description
  return

::class t
::method m
  do
    throw user x description 'thrown'
  catch user x
    throw propagate
  end
::method r
  use arg m
  return m~result
