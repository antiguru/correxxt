/* SetThreadTrace on the thread of the call, while a started method runs a loop: the request
   reaches the clause after the call, and the method's clauses are not traced.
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
  do until time('E') > 1.2
  end
  say 'B done'
