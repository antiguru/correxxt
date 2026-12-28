/* A program's halt ends the command it interrupts, on Windows: run with a
   directory to write in. The command runs a shell of its own, and each has more
   to do after a minute, so one that is left holds this program's output. A
   program that `start` gave a console of its own goes on. */
parse arg dir
own = dir'\own.txt'
later = '"ping -n 60 127.0.0.1 >nul & echo late"'
say 'plain' halted('cmd /c' later '& echo late')
say 'with start' halted('start "" /min cmd /c "ping -n 4 127.0.0.1 >nul & echo started>'own'"',
  '& cmd /c' later '& echo late')
do 200 until SysFileExists(own)
  call syssleep 0.1
end
say 'the program with its own console went on:' SysFileExists(own)
exit

halted:
  use arg command
  m = .waiter~new~start('work', command)
  call syssleep 1.5
  return m~halt m~result

::class waiter
::method work
  use arg command
  signal on halt
  address system command
  return 'not reached'
halt:
  return rc
