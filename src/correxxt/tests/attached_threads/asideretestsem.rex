/* setaside.rex with the started activity's comparator waiting, with no limit, on an event
   semaphore by its handle, a wait no callback makes. A thread of the extension attaches STEAL
   milliseconds after the wait begins and posts the semaphore and resets it at once, so the wait
   wakes, finds nothing to take and waits again; a second thread attaches GIVE milliseconds in
   and posts it, which ends the wait. STEAL and GIVE are environment variables.
   Before that 300 activities wait in a comparator for a message sent at the end, more than get a
   thread, so that the comparator's wait keeps the main program from running.
   spec: conc.locks.deviation.14 */
.environment~waiting = 0
.environment~gate = .message~new('gate', 'length')
do 300
  .holder~new~start('go')
end
do until .waiting = 300
  call SysSleep 0.05
end
.environment~handle = SysCreateEventSem()
.environment~thief = .taker~new
m1 = .message~new('abc', 'length')
t = .s~new~start('RUN', m1, value('STEAL', , 'ENVIRONMENT'), value('GIVE', , 'ENVIRONMENT'))
a = .array~of(2, 1)
a~sortWith(.c~new(m1))
say 'main sorted'
say t~result
do while AtDone() < 2
  call SysSleep 0.05
end
.gate~send
::requires 'attach' LIBRARY
::class holder
::method go
  .environment~waiting = .waiting + 1
  .array~of(2, 1)~sortWith(.holding~new)
::class s
::method run
  use arg m1, steal, give
  call AtSendAfter .thief, 'STEAL', steal
  call AtSendAfter .thief, 'GIVE', give
  m1~send
  b = .array~of(2, 1)
  b~sortWith(.w~new)
  return 'run posted'
::class c
::method init
  expose m
  use arg m
::method compare
  expose m
  use arg l, r
  say 'main got' m~result
  return l - r
::class w
::method compare
  use arg l, r
  rc = SysWaitEventSem(.handle)
  return l - r
::class taker
::method steal
  call SysPostEventSem .handle
  call SysResetEventSem .handle
::method give
  call SysPostEventSem .handle
::class holding
::method compare
  return .gate~result * 0
