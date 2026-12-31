/* What makes a message an attached thread sends stop the activity it interrupts: no thread is left
   for a wait, and that activity is inside a nested construct. CROWD starts 300 activities that each
   wait in a comparator, more than get a thread, until DISPERSE ends their waits. NESTED calls a
   routine from a comparator. EITHER calls a routine so, amid the crowd, where the environment
   variable CROWD is 1, and by itself otherwise.
   spec: conc.locks.deviation.14 */
::routine either public
  use arg routine
  if value('CROWD', , 'ENVIRONMENT') = 1 then call crowded routine
  else routine~call
::routine crowded public
  use arg routine
  call crowd
  call nested routine
  call disperse
::routine crowd public
  .environment~crowding = 0
  .environment~crowdgate = .message~new('gate', 'length')
  do 300
    .crowder~new~start('go')
  end
  do until .crowding = 300
    call SysSleep 0.05
  end
::routine disperse public
  .crowdgate~send
::routine nested public
  use arg routine
  .array~of(2, 1)~sortWith(.nesting~new(routine))
::class crowder
::method go
  .environment~crowding = .crowding + 1
  .array~of(2, 1)~sortWith(.waiting~new)
::class waiting
::method compare
  signal on halt
  return .crowdgate~result * 0
halt:
  return 0
::class nesting
::method init
  expose routine
  use arg routine
::method compare
  expose routine
  routine~call
  return 0
