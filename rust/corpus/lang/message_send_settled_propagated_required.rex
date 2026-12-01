/* A THROW PROPAGATE condition keeps the POSITION, PROGRAM and PACKAGE of
   the THROW when it is caught directly, when its failed send is settled, and
   in the message's errorCondition: from a method of a required package that
   throws and passes it on, and from a method of this program that passes on
   what a method of the required package threw. A condition RESULT raises
   again is this program's. */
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
  call sender m
catch c = user x
  call show 'unhandled', c
  call show 'unhandled errorCondition', m~errorCondition
end
m = .message~new(.relay~new, 'm', 'I', o)
do
  m~send
catch c = user x
  call show 'relay', c
  call show 'relay errorCondition', m~errorCondition
end
m = .message~new(o, 'm')
do
  m~send
catch user x
end
do
  m~result
catch c = user x
  call show 'result', c
end
exit

sender: procedure
  use arg m
  do
    m~send
  finally
    say 'sender clause' m~hasError
  end
  return

show: procedure
  use arg tag, c
  say tag': position' c~position 'propagated' c~propagated
  say '  program' filespec('name', c~program),
    'package' filespec('name', c~package~name)
  return

::requires 'thrower.cls'
::class relay
::method m
  use arg o
  do
    o~raw
  catch user x
    throw propagate
  end
