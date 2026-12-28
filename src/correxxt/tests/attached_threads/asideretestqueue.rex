/* asideretestsem.rex with the started activity's comparator reading a line of the session queue,
   which is empty, so it waits. A thread of the extension attaches STEAL milliseconds after the
   wait begins and queues a line and reads it back at once, so the wait wakes, finds the queue
   empty and waits again; a second thread attaches GIVE milliseconds in and queues a line, which
   ends the wait. STEAL and GIVE are environment variables. The two messages are unguarded, as in
   retestqueue.rex.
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
  return 'run read'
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
  x = .rexxqueue~new~lineIn
  return l - r
::class taker
::method steal unguarded
  queue 'fed'
  x = .rexxqueue~new~lineIn
::method give unguarded
  queue 'fed'
::class holding
::method compare
  return .gate~result * 0
