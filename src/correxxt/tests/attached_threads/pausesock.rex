/* pausecmd.rex with the routine called back accepting a connection on a listening socket, with no
   timeout, which a process the main program starts makes twelve seconds in. Another process ends
   the accept's wait, so it goes on (Deviation 14): after five seconds stderr says that the callback
   waits while the main program it stopped makes no progress, and the connection still ends it.
   spec: conc.locks.deviation.14 */
s = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
call SockBind s, 'a.'
call SockListen s, 1
call SockGetSockName s, 'n.'
'(sleep 12; bash -c "exec 3<>/dev/tcp/127.0.0.1/'n.port'") >/dev/null 2>&1 &'
.environment~listener = s
.environment~acceptor = .acceptor
.environment~done = 0
t = .waiter~new~start('go')
do until .environment~done = 1
end
say 'main saw done, result' t~result
::requires 'attach' LIBRARY
::requires 'rxsock' LIBRARY
::class waiter
::method go
  r = .routine~new('r', "x = .acceptor~accept; .environment~done = 1; return 'accepted' (x >= 0)")
  return AtPauseCall(300, r)
::class acceptor
::method accept class
  return SockAccept(.listener)
