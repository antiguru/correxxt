/* An attached thread's message arrives while the main program waits in a call into the extension,
   and itself makes a longer call into it. The main program's call returns first. The main program
   goes on only once the message has ended, so the guarded method that the message then sends to
   is free.
   spec: native.threads.attach.deviation.178 */
o = .holder~new
o~go
do while AtDone() < 1
  call SysSleep 0.05
end
say 'done'
::requires 'attach' LIBRARY
::class holder
::method go unguarded
  call AtSend self, 'CALLS'
  call AtPause 500
  say 'main goes on'
  self~hold
::method hold
  call SysSleep 1
  say 'hold ends'
::method guarded
  say 'guarded'
::method calls unguarded
  say 'message begins'
  call AtPause 1000
  self~guarded
  say 'message ends'
