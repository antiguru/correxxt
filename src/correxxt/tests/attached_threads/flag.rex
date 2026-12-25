/* An attached thread's message waits with GUARD OFF WHEN for a flag that the main program sets
   once the message is about to wait.
   spec: native.threads.attach.deviation.178 */
.environment~waits = 0
t = .ticks~new
t~flag = 0
call AtSend t, 'AWAITFLAG'
do until .environment~waits = 1
end
t~flag = 1
do while AtDone() < 1
  call SysSleep 0.05
end
say 'done'
::requires 'ticks.cls'
::requires 'attach' LIBRARY
