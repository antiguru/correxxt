/* A destination's guarded LINEOUT traps HALT. Start the unattached native thread's seven-second
   timer after installing the trap in the delivery itself. A second activity observes the entered
   delivery and must progress before the HALT reaches LINEOUT. LINEOUT traps it once and
   answers later lines at once.
   spec: instr.trace.delivery.owner, conc.halt.signal */
s = .sink~new
.traceoutput~destination(s)
m = .setter~new~start('go')
say 'start'
trace r
x = 1
trace off
say 'done, halted' s~halted
::requires 'attach' LIBRARY
::class sink
::attribute halted unguarded
::method init
  expose halted
  halted = 0
::method lineout guarded
  expose halted
  if halted then return 0
  signal on halt
  if AtHaltAfter(7000) = 0 then exit 1
  call AtStart
  do forever; end
halt:
  if AtOpened() = 0 then exit 1
  halted = halted + 1
  return 0
::class setter
::method go
  signal on halt
  do while AtStarted() = 0
    call syssleep 0.01
  end
  call AtOpen
  return
halt:
  return
