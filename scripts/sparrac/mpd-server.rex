-- A single loopback MPD connection. The oracle runs the same fixture for both clients.
socket = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.addr = '127.0.0.1'; a.port = 0
if SockBind(socket, 'a.') <> 0 then exit 1
if SockListen(socket, 1) <> 0 then exit 2
if SockGetSockName(socket, 'a.') <> 0 then exit 3
call lineout 'port', a.port
call lineout 'port'
client = SockAccept(socket)
if client < 0 then exit 4
lf = '0a'x
call SockSend client, 'OK MPD 0.24.0' || lf
pending = ''
do forever
  n = SockRecv(client, 'data', 1024)
  if n <= 0 then leave
  pending = pending || data
  do while pos(lf, pending) > 0
    parse var pending command (lf) pending
    select
      when command = 'status' then response = 'state: play' || lf
      when command = 'currentsong' then response = 'Title: Test song' || lf || 'Artist: Test artist' || lf
      otherwise exit 5
    end
    say command
    call SockSend client, response || 'OK' || lf
  end
end
call SockClose client
call SockClose socket
::requires 'rxsock' library
