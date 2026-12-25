/* An attached thread's unguarded message says a line, then reads an attribute through its guarded
   getter, of an object whose guarded method the main program runs, the method that started the
   thread. The method runs until the message is about to wait for the guard.
   spec: native.threads.attach.deviation.178 */
.environment~waits = 0
g = .holder~new
g~holdget
do while AtDone() < 1
  call SysSleep 0.05
end
say 'done'
::requires 'attach' LIBRARY
::class holder
::attribute count
::method init
  expose count
  count = 0
::method holdget
  call AtSend self, 'GETLATER'
  do until .environment~waits = 1
  end
::method getlater unguarded
  say 'getlater runs'
  .environment~waits = 1
  return self~count
