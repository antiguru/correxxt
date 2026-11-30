/* The CALL ON handlers that the clause leaving a block with a FINALLY clause
   queued run as the FINALLY clause starts, in the order raised, before its
   first instruction: with a CATCH clause further out, with a SIGNAL ON trap
   that takes the condition afterwards, and for an EXIT from a function. */
call on notready
call caughtOutside
call trapped
say f()
exit

caughtOutside:
  do
    do
      x = linein('no-such-file.txt') || linein('no-such-file-2.txt') || (1/0)
    finally
      say 'clause, sigl' sigl
    end
  catch syntax
    say 'caught' rc
  end
  return

trapped:
  signal on syntax name trap
  do
    x = linein('no-such-file.txt') || (1/0)
  finally
    say 'clause before the trap'
  end
  return
trap:
  say 'trapped' rc sigl
  return

f:
  do
    x = linein('no-such-file.txt') || g()
  finally
    say 'clause before the exit'
  end
  return 'not reached'
g:
  exit 3

notready:
  say 'handler' sigl condition('D')
  return
