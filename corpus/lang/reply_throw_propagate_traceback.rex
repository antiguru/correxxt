/* A condition taken before a REPLY and passed on by THROW PROPAGATE after it
 * is reported on the method's new activity with the sender's traceback line,
 * as RAISE PROPAGATE's is: by a SIGNAL ON trap, by a CATCH clause, and for a
 * thrown USER condition. */
o = .t~new
say 'signal' o~bysignal
call SysSleep 0.2
say 'catch' o~bycatch
call SysSleep 0.2
say 'user' o~byuser
call SysSleep 0.2
say 'main done'
exit

::routine divide
  x = 1/0
::routine thrower
  throw user boo description 'd'

::class t
::method bysignal
  signal on syntax name handler
  call divide
  return
handler:
  reply 'answered'
  throw propagate
::method bycatch
  do
    call divide
  catch syntax
    reply 'answered'
    throw propagate
  end
::method byuser
  do
    call thrower
  catch user boo
    reply 'answered'
    throw propagate
  end
