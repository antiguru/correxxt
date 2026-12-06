/* A failed send whose sender takes the condition itself is settled before
   the sender's FINALLY clauses run: a trap, ANY, an inherited trap, a CATCH
   outside two FINALLY clauses, and before a queued CALL ON handler. */
call trapped
call trappedAny
signal on syntax name inherited
call inheritor .message~new(.t~new, 'bad')~~notify(.n~new('inherited'))
inherited:
say 'inherited trap:' condition('C')
call nested
call queued
call quiet
call methods
exit

trapped:
  m = .message~new(.t~new, 'bad')~~notify(.n~new('trap'))
  signal on syntax name trappedOut
  do
    m~send
  finally
    say 'trap clause' m~completed m~hasError m~errorCondition~code
  end
trappedOut:
  say 'trap taken' m~completed m~hasError
  return

trappedAny:
  m = .message~new(.t~new, 'bad')~~notify(.n~new('any'))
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
  m = .message~new(.t~new, 'bad')~~notify(.n~new('nested'))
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
  catch syntax
    say 'nested caught' m~completed m~hasError
  end
  return

queued:
  m = .message~new(.t~new, 'bad')~~notify(.n~new('queued'))
  call on notready name notReady
  do
    do
      x = linein('/nonexistent/settled/zz') || m~send
    finally
      say 'queued clause' m~completed m~hasError
    end
  catch syntax
    say 'queued caught' m~completed m~hasError
  end
  call off notready
  return
notReady:
  say 'notready handler' m~completed m~hasError
  return

quiet:
  m = .message~new(.t~new, 'bad')
  signal on syntax name quietOut
  do
    m~send
  finally
    say 'quiet clause' m~completed m~hasError (m~errorCondition~class~id)
  end
quietOut:
  return

methods:
  do via over 'sendWith messageComplete triggered'~makearray(' ')
    m = .message~new(.t~new, 'bad')~~notify(.n~new(via))
    do
      do
        select case via
          when 'sendWith' then m~sendWith(.t~new, .array~new)
          when 'messageComplete' then m~messageComplete(1)
          otherwise m~triggered(1)
        end
      finally
        say via 'clause' m~completed m~hasError
      end
    catch syntax
      say via 'caught'
    end
  end
  return

::class t
::method bad
  return 1/0
::class n inherit MessageNotification
::method init
  expose name
  use arg name
::method messageComplete
  expose name
  say 'notified' name arg(1)~completed arg(1)~hasError
