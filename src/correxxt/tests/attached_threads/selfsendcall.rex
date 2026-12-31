/* As selfsend.rex, but the main program is inside a library's call until the method waits, so that
   the main program's end comes after the wait.
   spec: conc.activities.deviation.20 */
m = .message~new(.k~new, 'run')
.environment~mm = m
call AtSend m, 'SEND'
call AtPause 500
say 'main done'
::class k
::method run
  say 'in run'
  say .environment~mm~result
::requires 'attach' LIBRARY
