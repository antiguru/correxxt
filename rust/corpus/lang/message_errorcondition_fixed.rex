/* A failed send's errorCondition object is fixed once the send is settled:
   no trap writes into it, result sets RC, ERRORTEXT and MESSAGE from a CODE
   Rexx code changed in the copy it raises alone, and a send failing untrapped
   in a started activity keeps an object of its own
   (r[class.message.errorcondition.fixed], r[class.message.result.changed]). */
say '-- sender catch'
m = .message~new(.t~new, 'foo')
do
  m~send
catch syntax
  call show m, 'caught'
end
call reraise m
say '-- sender signal on'
m = .message~new(.t~new, 'foo')
call senderSignal m
call show m, 'trapped'
call reraise m
say '-- caller catch'
m = .message~new(.t~new, 'foo')
do
  call plain m
catch syntax
  call show m, 'caught'
end
call reraise m
say '-- re-raised result fails another send'
m = .message~new(.t~new, 'foo')
do; m~send; catch syntax; nop; end
m2 = .message~new(.u~new, 'ask', 'I', m)
do
  m2~send
catch syntax
  call show m2, 'caught'
  call show m, 'first'
end
call reraise m2
say '-- propagated condition fails another send'
m3 = .message~new(.u~new, 'passOn')
signal on syntax name passed
m3~send
passed:
signal off syntax
call show m3, 'trapped'
call reraise m3
say '-- untrapped in a started activity'
m = .message~new(.t~new, 'foo')
r = .runner~new~start('go', m)
r~wait
call show m, 'started'
signal on syntax name startRaised
x = r~result
startRaised:
signal off syntax
say 'start result raised' condition('O')~code (m~errorCondition == r~errorCondition)
call show m, 'after'
call show r, 'start message'
call changedObject; exit

reraise: procedure
  use arg m
  do 2
    do
      x = m~result
    catch c = syntax
      say 'result caught' c~code c~instruction
    end
    call show m, 'after catch'
    call trapResult m
    call show m, 'after signal'
  end
  return

trapResult: procedure
  use arg m
  signal on syntax
  x = m~result
  return
syntax:
  say 'result trapped' condition('O')~code condition('O')~instruction
  return

senderSignal: procedure
  use arg m
  signal on syntax
  m~send
  return
syntax:
  return

::routine plain
  use arg m
  m~send

::routine show
  use arg m, label
  e = m~errorCondition
  say ' ' label 'code' e~code 'instruction' e~hasIndex('INSTRUCTION') -
    'position' e~position 'propagated' e~propagated
::class t
::method foo
  raise syntax 40.1 array('first')
::class u
::method ask
  use arg m
  return m~result
::method passOn
  signal on syntax
  x = 1/0
syntax:
  raise propagate
::class runner
::method go
  use arg m
  m~send
::class v
::method divide
  return 1/0

::routine showText
  use arg e, label
  say ' ' label 'code' e~code 'rc' e~rc 'additional' e~hasIndex('ADDITIONAL')
  say '   ' e~errortext '|' e~message

::routine changedObject
  say '-- result after Rexx code changed the object'
  m = .message~new(.v~new, 'divide')
  do; m~send; catch syntax; nop; end
  e = m~errorCondition
  e['CODE'] = '40.1'
  e['ADDITIONAL'] = .array~of('ZROUT')
  call showText e, 'changed'
  do
    x = m~result
  catch c = syntax
    call showText c, 'result caught'
  end
  call showText e, 'after'
  e~remove('ADDITIONAL')
  do
    x = m~result
  catch c = syntax
    say ' ' 'result caught additional' c~additional~items
  end
  call showText e, 'removed'
