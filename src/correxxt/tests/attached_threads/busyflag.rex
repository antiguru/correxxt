/* An attached thread's message loops in Rexx until a second attached thread's message, sent while
   it loops, sets a flag. WAITS=1 has the main program wait on an event semaphore meanwhile, so that
   no activity but the looping one is ready.
   spec: native.threads.attach */
.environment~flag = 0
.environment~sem = .eventsemaphore~new
call AtSend .looper~new, 'GO'
call AtSendAfter .setter~new, 'GO', 500
if value('WAITS', , 'ENVIRONMENT') = 1 then .sem~wait
else do until .sem~isPosted
  call SysSleep 0.05
end
say 'done'
do while AtDone() < 2
  call SysSleep 0.05
end
::requires 'attach' LIBRARY
::class looper
::method go
  do until .flag = 1
  end
  say 'flag seen'
  .sem~post
::class setter
::method go
  say 'flag set'
  .environment~flag = 1
