/* The main activity forks while native code that another activity called on the program's first
   thread keeps that thread, so that main runs on another one, which is then the only one of the
   child. A thread that opens the FIFO ends in the child, whose C library then frees the stacks of
   the threads that the child lacks. */
fifo = SysTempFileName('fork????')
'mkfifo' fifo
busy = .array~of(2, 1)
pause = .worker~new~start('sorts', busy)
call SysSleep 0.2
do kind over .array~of('exit', 'end', 'error', 'starts', 'forks', 'waits')
  'echo written >' fifo '&'
  if SysFork() \= 0 then do
    say kind SysWait() / 256
    iterate
  end
  pipe = .stream~new(fifo)
  opened = pipe~open('read')
  pipe~close
  call SysSleep 0.05
  select case kind
    when 'exit' then do
      say linein('/proc/self/comm')
      .output~flush
      exit 4
    end
    when 'end' then leave
    when 'error' then say 1 / 0
    when 'starts' then do
      late = .worker~new~start('ends')
      exit .worker~new~start('answers', 5)~result
    end
    when 'forks' then do
      if SysFork() = 0 then exit 6
      exit SysWait() / 256 + 1
    end
    otherwise do
      worker = .worker~new
      worker~message = .message~new(worker, 'waits')
      worker~message~send
    end
  end
end
if kind \= 'end' then do
  call SysFileDelete fifo
  say pause~result
end
::requires 'attach' LIBRARY
::class worker
::attribute message
::method sorts
  use arg busy
  busy~sortWith(.pauses~new)
  return 'sorted'
::method answers unguarded
  use arg value
  call SysSleep 0.05
  return value
::method ends unguarded
  call SysSleep 0.2
  say 'a late activity of the child'
::method waits unguarded
  expose message
  return message~result
::class pauses subclass comparator
::method compare
  call AtPause 1500
  return 0
