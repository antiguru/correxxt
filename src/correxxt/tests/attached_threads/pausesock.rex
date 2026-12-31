/* pausecmd.rex with the method accepting a connection on a listening socket, with no timeout, which
   a process the main program starts makes twelve seconds in. Another process ends the accept's
   wait, so it goes on (Deviation 14): after five seconds stderr says that the callback waits while
   the main program it stopped makes no progress, and the connection still ends it.
   No thread is left for a wait and the main program is in a comparator, so the message stops it.
   spec: conc.locks.deviation.14 */
call crowded .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::requires 'rxsock' LIBRARY
::routine body
  s = SockSocket('AF_INET', 'SOCK_STREAM', 0)
  a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
  call SockBind s, 'a.'
  call SockListen s, 1
  call SockGetSockName s, 'n.'
  '(sleep 12; bash -c "exec 3<>/dev/tcp/127.0.0.1/'n.port'") >/dev/null 2>&1 &'
  .environment~listener = s
  .environment~acceptor = .acceptor
  .environment~done = 0
  call AtSendAfter .waiter~new, 'GO', 300
  do until .environment~done = 1
  end
  say 'main saw done, result' .environment~answer
::class waiter
::method go
  x = .acceptor~accept
  .environment~answer = 'accepted' (x >= 0)
  .environment~done = 1
::class acceptor
::method accept class
  return SockAccept(.listener)
