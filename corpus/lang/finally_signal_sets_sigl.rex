/* A SIGNAL that leaves a block sets SIGL to its own line when it completes,
   whatever a call in the FINALLY clause set SIGL to meanwhile. */
call plain
call byValue
call fromLoop
call nested
exit

plain:
  do
    signal there1
  finally
    call r
  end
there1:
  say 'plain' sigl
  return

byValue:
  do
    signal value 'THERE2'
  finally
    call r
  end
there2:
  say 'value' sigl
  return

fromLoop:
  loop i = 1 to 2
    if i = 2 then signal there3
  finally
    call r
  end
there3:
  say 'loop' sigl i
  return

nested:
  do
    do
      signal there4
    finally
      call r
    end
  finally
    call r
  end
there4:
  say 'nested' sigl
  return

r:
  return
