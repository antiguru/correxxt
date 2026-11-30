/* A CALL ON handler that the failing clause queued runs called from the
   FINALLY clause, so an EXIT in it raises 98.953, and the traceback names the
   failing clause as its caller. */
call on notready
do
  x = linein('no-such-file.txt') || (1/0)
finally
  say 'not reached'
end
exit
notready:
  say 'handler' sigl
  exit 5
