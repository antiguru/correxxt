/* A send that a thrown condition ends is settled as one that SYNTAX ends:
   before the sender's FINALLY clauses where the sender takes the condition
   itself, with a trap, ANY, an inherited trap or a CATCH outside two FINALLY
   clauses, and as it leaves the sender where the sender does not. */
call trapped
call trappedAny
signal on user stop name inherited
call inheritor .message~new(.t~new, 'thr')~~notify(.n~new('inherited'))
inherited:
say 'inherited trap:' condition('C')
call nested
call unhandled
exit

trapped:
  m = .message~new(.t~new, 'thr')~~notify(.n~new('trap'))
  signal on user stop name trappedOut
  do
    m~send
  finally
    say 'trap clause' m~completed m~hasError (m~errorCondition \== .nil)
  end
trappedOut:
  say 'trap taken' m~completed m~hasError
  return

trappedAny:
  m = .message~new(.t~new, 'thr')~~notify(.n~new('any'))
  signal on any name anyOut
  do
    m~send
  finally
    say 'any clause' m~completed m~hasError
  end
anyOut:
  say 'any taken' m~completed m~hasError
  return

inheritor:
  use arg m
  do
    m~send
  finally
    say 'inheritor clause' m~completed m~hasError
  end
  return

nested:
  m = .message~new(.t~new, 'thr')~~notify(.n~new('nested'))
  do
    do
      do
        m~send
      finally
        say 'inner clause' m~completed m~hasError
      end
    finally
      say 'outer clause' m~completed m~hasError
    end
  catch user stop
    say 'nested caught' m~completed m~hasError
  end
  return

unhandled:
  m = .message~new(.t~new, 'thr')~~notify(.n~new('unhandled'))
  do
    do
      call sender m
    finally
      say 'caller clause' m~completed m~hasError
    end
  catch user stop
    say 'caller caught' m~completed m~hasError
  end
  return

sender: procedure
  use arg m
  do
    m~send
  finally
    say 'sender clause' m~completed m~hasError
  end
  return

::class t
::method thr
  throw user stop description 'halted'
::class n inherit MessageNotification
::method init
  expose name
  use arg name
::method messageComplete
  expose name
  say 'notified' name arg(1)~completed arg(1)~hasError
