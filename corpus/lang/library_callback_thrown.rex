/* A condition thrown in Rexx code a native method calls back into crosses the
   native call: r[instr.throw.propagation], r[instr.throw.kind]. */
t = .t~new
r = .routine~new("alarm", .array~of("code = 7", -
  "throw user boom description ('door' code) additional ('left open')", "return code"))
c = t~TestCallRoutineConditionObject(r, .array~new)
say "object" c~condition c~description c~additional c~thrown
do
  report = t~TestCallRoutineCondition(r, .array~new)
  say "not thrown again"
catch c = user boom
  say "catch" c~description c~additional c~thrown
end
do
  call calltrapped t, r
catch c = user boom
  say "past call on" c~description c~thrown
end
call signalled t, r
do
  x = t~TestSendMessage0(.boom~new, "boom")
  say "send returned"
catch c = user boom
  say "send catch" c~description c~thrown
end
do
  x = t~TestCallRoutine(r, .array~new)
  say "call returned"
catch c = user boom
  say "call catch" c~description c~thrown
end
exit
calltrapped: procedure
  use arg t, r
  call on user boom name h
  report = t~TestCallRoutineCondition(r, .array~new)
  say "not here"
  return
h:
  say "call on handler ran"
  return
signalled: procedure
  use arg t, r
  signal on user boom name s
  report = t~TestCallRoutineCondition(r, .array~new)
  say "not here"
  return
s:
  say "signal" condition("D") condition("O")~thrown
  return
::class t
::method TestCallRoutine EXTERNAL "LIBRARY orxmethod TestCallRoutine"
::method TestCallRoutineCondition EXTERNAL "LIBRARY orxmethod TestCallRoutineCondition"
::method TestCallRoutineConditionObject EXTERNAL "LIBRARY orxmethod TestCallRoutineConditionObject"
::method TestSendMessage0 EXTERNAL "LIBRARY orxmethod TestSendMessage0"
::class boom
::method boom
  throw user boom description 'm1'
