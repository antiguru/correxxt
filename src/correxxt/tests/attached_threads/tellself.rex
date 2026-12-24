/* A guarded library method sends a guarded message to its own object, whose lock another activity
   took while the library blocked and holds asleep. */
o = .k~new
w = o~start('hold')
say o~steps('bt', o)
say w~result
::requires 'attach' LIBRARY
::class k
::method steps external "LIBRARY attach AtSteps"
::method tell
  say 'tell'
::method hold
  call SysSleep 0.3
  return 'held'
