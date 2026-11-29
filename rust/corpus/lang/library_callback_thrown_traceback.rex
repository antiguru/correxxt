/* A condition thrown below a native call keeps that call's level in its
   traceback: r[instr.throw.propagation]. */
t = .t~new
r = .routine~new("r", "throw user boom description 'd1'")
signal on user boom name s1
call viaroutine t, r
s1:
call show condition("O")
signal on user boom name s2
x = t~TestSendMessage0(.boom~new, "boom")
s2:
call show condition("O")
exit
show: procedure
  use arg c
  tb = c~traceback~allItems
  say c~condition tb~items tb[1]~strip tb[tb~items]~strip c~position
  return
viaroutine: procedure
  use arg t, r
  report = t~TestCallRoutineCondition(r, .array~new)
  return
::class t
::method TestCallRoutineCondition EXTERNAL "LIBRARY orxmethod TestCallRoutineCondition"
::method TestSendMessage0 EXTERNAL "LIBRARY orxmethod TestSendMessage0"
::class boom
::method boom
  throw user boom description 'm1'
