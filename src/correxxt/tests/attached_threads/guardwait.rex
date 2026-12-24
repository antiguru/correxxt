/* The second call waits for the lock when it uses an object variable, and not before, while the
   first call holds it. A third activity runs meanwhile. */
o = .o~new
first = o~start('steps', 'vbbbbbt', .teller~new('first'))
call SysSleep 0.05
second = o~start('steps', 'tvt', .teller~new('second'))
call SysSleep 0.1
say 'main goes on'
first~result
second~result
say 'done'
::requires 'attach' LIBRARY
::class o
::method steps external 'LIBRARY attach AtSteps'
::class teller
::method init
  expose name
  use arg name
::method tell
  expose name
  use arg step
  say name step
