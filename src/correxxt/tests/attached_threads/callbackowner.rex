/* Callbacks wait for the lock of a method whose own library calls call back too. */
.local~shared = .k~new
owner = .worker~new~start('owns')
call SysSleep 0.05
workers = .array~new
do 10
  workers~append(.worker~new~start('calls'))
end
owner~wait
do worker over workers
  worker~wait
end
say 'done'
::requires 'attach' LIBRARY
::class k
::method slow
  do 15
    call AtPauseCall 20, .routines~nothing
  end
::method quick
::class worker
::method owns
  .shared~slow
::method calls
  call AtPauseCall 1, .routines~asks
::routine asks
  .shared~quick
  return 0
::routine nothing
  return 0
