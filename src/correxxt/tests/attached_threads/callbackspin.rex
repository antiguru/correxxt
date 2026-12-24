/* Callbacks wait until a flag is set, which only the last of them to begin does, while another
   activity keeps running. */
spinner = .worker~new~start('spins')
workers = .array~new
do 3
  workers~append(.worker~new~start('calls', .routines~waits))
end
call SysSleep 0.2
workers~append(.worker~new~start('calls', .routines~sets))
do worker over workers
  worker~wait
end
spinner~wait
say 'done'
::requires 'attach' LIBRARY
::class worker
::method calls
  use arg handler
  call AtPauseCall 20, handler
::method spins
  do while .environment['CALLBACKSPIN'] == .nil
  end
::routine waits
  do while .environment['CALLBACKSPIN'] == .nil
    call SysSleep 0.01
  end
  return 0
::routine sets
  .environment['CALLBACKSPIN'] = 1
  return 0
