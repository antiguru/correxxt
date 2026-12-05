/* A thrown condition from a failed send inside a DO with a FINALLY clause
   keeps the objects its THROW named (ADDITIONAL, RC, and the string of
   DESCRIPTION) in the CATCH clause that takes it and in the send's
   errorCondition, as it does with no FINALLY; so does a raised SYNTAX
   condition's DESCRIPTION. */
m = .message~new(.t~new, 'boom')
do
  call sender m
catch c = user x
  say 'catch:' c~description~class '['c~description~changestr('0a'x, '+')']' c~additional~class
  e = m~errorCondition
  say 'errorCondition:' e~description~class '['e~description~changestr('0a'x, '+')']' e~additional~class
end
m = .message~new(.t~new, 'boomerr')
do
  call sender m
catch c = error
  say 'catch:' c~rc~class '['c~rc~toString(, '+')']'
  e = m~errorCondition
  say 'errorCondition:' e~rc~class '['e~rc~toString(, '+')']'
end
m = .message~new(.t~new, 'boomsyntax')
do
  call sender m
catch c = syntax
  say 'catch:' c~description~class '['c~description']' c~additional~class c~additional~items
  e = m~errorCondition
  say 'errorCondition:' e~description~class '['e~description']' e~additional~class
end
m = .message~new(.t~new, 'boom')
do
  call nofinally m
catch c = user x
  say 'no finally:' c~description~class '['c~description~changestr('0a'x, '+')']' c~additional~class
end
exit

sender: procedure
  use arg m
  do
    m~send
  finally
    say 'finally'
  end
  return

nofinally: procedure
  use arg m
  do
    m~send
  catch user zzz
    nop
  end
  return

::class t
::method boom
  throw user x description (.array~of(1, 2)) additional (.array~of('a'))
::method boomerr
  throw error (.array~of(9))
::method boomsyntax
  raise syntax 93.900 additional ('zz') description 'dd'
