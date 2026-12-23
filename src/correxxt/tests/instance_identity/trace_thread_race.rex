/* SetThreadTrace on the thread of the call, while a started method runs a loop: the request
   reaches the clause after the call, and the method's clauses are not traced. The method makes
   a request of its own while the call waits, which its own next clause serves.
   spec: native.threads.trace */
o = .b~new
o~start('loop')
call htthreadtracerace
say 'A after'
exit
::requires 'halttrace' LIBRARY
::class b
::method loop
  call time 'R'
  do until time('E') > 0.45
  end
  call htthreadtrace 0
  do until time('E') > 1.2
  end
  say 'B done'
