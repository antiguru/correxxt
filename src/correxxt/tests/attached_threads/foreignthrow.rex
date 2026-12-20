/* A thread a native call starts, which attaches to nothing, calls each throw member through that
   call's own context while the call joins it, from a routine's call context and a method's: the
   member returns to the thread, having done nothing, and the call raises 98.983 once it returns.
   spec: native.threads.context.deviation.19 */
thrower = .Thrower~new
do member = 0 to 5
  say member routine(member) method(thrower, member)
end
exit

routine: procedure
  signal on syntax
  return 'answered' AtForeignThrow(arg(1))

method: procedure
  signal on syntax
  return 'answered' arg(1)~throw(arg(2))

syntax:
  return 'trapped' condition('o')~code

::class Thrower
::method throw external 'LIBRARY attach AtForeignThrowMethod'
::requires 'attach' LIBRARY
