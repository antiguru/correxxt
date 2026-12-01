/* A failed send whose own condition is thrown, or whose own SYNTAX a thrown
   condition replaces, is settled with the condition of its own send: a THROW,
   a THROW PROPAGATE or a SYNTAX condition that a FINALLY clause raises and
   that ends the code that made the send settles nothing. The condition object
   of a thrown failure is fixed: it has its THROWN entry and no INSTRUCTION
   entry, and neither the CATCH clause that takes the condition nor a trap of
   the one that result raises again writes into it. A send made again in the
   FINALLY clause settles the message by itself. */
m = .message~new(.t~new, 'syn')~~notify(.n~new('syntax, finally throws'))
do
  call finThrow m
catch c = user y
  say 'caught' c~condition m~completed m~hasError m~errorCondition~condition m~errorCondition~code
end
m = .message~new(.t~new, 'thr')~~notify(.n~new('thrown, finally divides'))
do
  call finSyntax m
catch c = syntax
  say 'caught' c~code m~completed m~hasError m~errorCondition~condition m~errorCondition~description
end
m = .message~new(.t~new, 'thr')~~notify(.n~new('thrown, finally throws'))
do
  call finThrow m
catch c = user y
  say 'caught' c~condition m~errorCondition~condition
end
m = .message~new(.t~new, 'syn')~~notify(.n~new('syntax, finally propagates'))
do
  call finPropagate m
catch c = user y
  say 'caught' c~condition m~errorCondition~condition
end
m = .message~new(.t~new, 'thr')~~notify(.n~new('thrown, finally propagates'))
do
  call finPropagate m
catch c = user y
  say 'caught' c~condition m~errorCondition~condition
end
m = .message~new(.t~new, 'thr')
do
  m~send
catch c = user x
  e = m~errorCondition
  say 'fixed' c~instruction e~hasIndex('INSTRUCTION') e~thrown (c == e)
end
line = e~position
signal on user x name again
r = m~result
again:
say 'again' condition('O')~instruction e~hasIndex('INSTRUCTION') -
  (m~errorCondition == e) (e~position = line)
t = .t~new
m = .message~new(t, 'maybe')~~notify(.n~new('sent again'))
do
  call resend t, m
catch c = user x
  say 'caught' c~condition m~hasError m~result
end
exit

finThrow: procedure
  use arg m
  do
    m~send
  finally
    throw user y
  end

finSyntax: procedure
  use arg m
  do
    m~send
  finally
    x = 1/0
  end

finPropagate: procedure
  use arg m
  do
    m~send
  finally
    do
      throw user y
    catch user y
      throw propagate
    end
  end

resend: procedure
  use arg t, m
  do
    m~send
  finally
    t~ok = 1
    m~send
    say 'sent again:' m~result
  end
  return

::class t
::attribute ok
::method init
  self~ok = 0
::method syn
  raise syntax 40.1 array('x')
::method thr
  throw user x description 'own'
::method maybe
  if self~ok then return 'good'
  throw user x
::class n inherit MessageNotification
::method init
  expose name
  use arg name
::method messageComplete
  expose name
  e = arg(1)~errorCondition
  if e == .nil then say 'notified' name': no error'
  else say 'notified' name':' e~condition e~hasIndex('INSTRUCTION') e~thrown
