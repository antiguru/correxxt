/* A destination's guarded LINEOUT loops until a thread of the extension, which never attaches,
   raises a flag of the extension's own. The thread's seven-second timer starts in the actual
   delivery, longer than the five-second stalled trace bound. A second activity observes the
   entered delivery and must run before its flag is raised.
   spec: instr.trace.delivery.others */
.traceoutput~destination(.sink~new)
m = .setter~new~start('go')
say 'start'
trace r
x = 1
trace off
say 'done' m~result
::requires 'attach' LIBRARY
::class sink
::method lineout guarded
  if AtStarted() = 0 then do
    if AtRaiseAfter(7000) = 0 then exit 1
    call AtStart
  end
  do while AtRaised() = 0; end
  return 0
::class setter
::method go
  do while AtStarted() = 0
    call syssleep 0.01
  end
  if AtRaised() then return 'late'
  return 'set'
