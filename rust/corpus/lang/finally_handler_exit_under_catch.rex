/* A CALL ON handler that the failing clause queued runs as a CATCH clause
   takes the condition; an EXIT in it leaves through the FINALLY clauses of
   the blocks still open, at every level, as any EXIT does. */
call r
say 'not reached'
exit
r:
  call on notready
  do
    do
      x = linein('no-such-file.txt') || (1/0)
    catch syntax
      say 'not reached'
    finally
      say 'inner finally'
    end
  finally
    say 'outer finally'
  end
  say 'not reached'
  return
notready:
  say 'handler' sigl
  exit 7
