/* A failing clause queues a CALL before leaving a protected block.
   On the SIGNAL path the original label executes its first clause
   before the pending handler runs. The outer-CATCH and function EXIT
   cases below also record where the handler runs relative to cleanup. */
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
