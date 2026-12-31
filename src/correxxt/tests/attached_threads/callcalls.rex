/* An attached thread's message arrives while the main program waits in a call into the extension,
   and itself makes a longer call into it. The main program's call returns first, and the
   main program goes on beside the message, whose guarded send then waits for the guard that the
   main program holds.
   spec: native.threads.attach */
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
