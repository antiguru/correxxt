---
element: "rxftp"
kind: class
rexxref: "RxFtp Class Library Reference > RxFtp Method Reference"
deviations: [263]
---

# rxftp

`rxftp.cls` is a client of an FTP server, as RFC 959 describes it. An instance of
`rxftp` holds one session. The class uses [the rxsock library](r:rxsock.index.available).
The examples run a server in the same program, as a class of their own that
shows every line that it is sent.

## The session

r[pkg.rxftp.creation]
`new` ignores its arguments. The names of all methods begin with `Ftp`, but for six
attributes. `BufSize` is the greatest number of bytes that one read takes. It has
to be a whole number that is not negative. `CR_Remove` says whether [an ASCII
transfer](r:pkg.rxftp.type) loses its carriage returns, and `Debug` whether the
class shows what it does. What it shows then is unspecified. `CmdResponse`,
`FtpErrno` and `Response` tell [what came of the methods](r:pkg.rxftp.result).
`FtpVersion` answers the version of the class.

```rexx
ftp = .rxftp~new('ignored')
say ftp~class~superclass~id ftp~ftpVersion
say ftp~bufSize ftp~cr_remove ftp~debug '['ftp~ftpErrno']' ftp~response
say ftp~cmdResponse~class~id ftp~cmdResponse~items ftp~ftpGetType ftp~ftpGetMode
ftp~bufSize = 8192
say ftp~bufSize
signal on syntax
ftp~bufSize = 'many'
syntax: say condition('o')~code
::requires "rxftp.cls"
```

```output
Object 4.3.0
4096 1 0 [] 
Array 0 ASCII PASSIVE
8192
93.906
```

r[pkg.rxftp.login]
`FtpSetUser` connects to a server and logs in. It takes the name or the address of
the host, then a colon and a port if that is not 21, and as options the user,
the password and the account. The user is `anonymous` where it is left out. A
password is sent in any case, and where it is left out it is a placeholder that is
unspecified. An account is sent only if there is one. At last the class asks for
the system of the server, and `Response` has it. An instance that has a session
can't begin another one. If the server refuses the password, the session ends.

```rexx
server = .server~new
ftp = .rxftp~new
say ftp~ftpSetUser(server~address, 'user', 'secret', 'dept 7') ftp~response[1]
say ftp~ftpSetUser(server~address, 'user', 'secret') ftp~ftpErrno
say ftp~ftpLogoff
do host over '', '127.0.0.1:1', '127.0.0.1:ftp'
  say '['host']' ftp~ftpSetUser(host) ftp~ftpErrno
end
answers = .Table~of(('PASS', '530 no'))
say ftp~ftpSetUser(.server~new(answers)~address, 'user', 'guess') ftp~ftpErrno
say ftp~ftpPwd ftp~ftpErrno
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
server|USER user
server|PASS secret
server|ACCT dept 7
server|SYST
0 ok
-1 FTPCOMMAND
server|QUIT
0
[] -1 FTPHOST
[127.0.0.1:1] -1 FTPCONNECT
[127.0.0.1:ftp] -1 FTPCOMMAND
server|USER user
server|PASS guess
server|QUIT
-1 FTPLOGIN
-1 FTPCOMMAND
```

r[pkg.rxftp.logoff]
`FtpLogoff` ends the session, if there is one, and answers 0. The instance is then
as a new one, with the attributes that a new one has, and can begin another
session.

```rexx
ftp = .rxftp~new
do name over 'one', 'two'
  ftp~ftpSetUser(.server~new~address, name, 'secret')
  ftp~bufSize = 100
  ftp~ftpSetMode('ACTIVE')
  say ftp~ftpGetMode ftp~cmdResponse~items
  say ftp~ftpLogoff ftp~ftpGetMode ftp~bufSize ftp~cmdResponse~items ftp~response
end
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
server|USER one
server|PASS secret
server|SYST
ACTIVE 7
server|QUIT
0 PASSIVE 4096 0 
server|USER two
server|PASS secret
server|SYST
ACTIVE 7
server|QUIT
0 PASSIVE 4096 0 
```

r[pkg.rxftp.result]
A method answers 0 when it has done its work and -1 otherwise, but for
`FtpVersion`, `FtpGetType` and `FtpGetMode`. After -1, `FtpErrno` says why:
`FTPHOST` for a host that is not known, `FTPSOCKET` where there is no socket,
`FTPCONNECT` where no server answers or it is not ready, `FTPLOGIN` for a user,
password or account that is refused, and `FTPCOMMAND` for anything else, also a
method that needs a session without one. The work is done when the code of the
server's last reply begins with 2. After a success `FtpErrno` is the null string,
but `FtpGetType`, `FtpTrace`, `FtpTraceLog` and `FtpTraceLogoff` leave it as it
was. `Response` is an `Array` with the lines that a method brings, which is empty
for one that brings none. `CmdResponse` is an `Array` of all commands of the
session and all lines of the replies, in their order.

```rexx
answers = .Table~of(('CWD', '550 no such directory'), ('DELE', '350 what?'))
ftp = .rxftp~new
say ftp~ftpDelete('a') ftp~ftpErrno
ftp~ftpSetUser(.server~new(answers)~address, 'user', 'secret')
say ftp~ftpMkDir('a') '['ftp~ftpErrno']' ftp~response~items
say ftp~ftpChDir('b') ftp~ftpErrno
say ftp~ftpDelete('c') ftp~ftpErrno
do line over ftp~cmdResponse
  say 'client|'line
end
ftp~ftpLogoff
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
-1 FTPCOMMAND
server|USER user
server|PASS secret
server|SYST
server|MKD a
0 [] 0
server|CWD b
-1 FTPCOMMAND
server|DELE c
-1 FTPCOMMAND
client|220 come in
client|USER user
client|200 ok
client|PASS secret
client|200 ok
client|SYST
client|200 ok
client|MKD a
client|200 ok
client|CWD b
client|550 no such directory
client|DELE c
client|350 what?
server|QUIT
```

## Commands

r[pkg.rxftp.command]
Some methods send one command with their argument, which is required: `FtpChDir`
sends `CWD`, `FtpMkDir` `MKD`, `FtpRmDir` `RMD` and `FtpDelete` `DELE`. `FtpRename`
takes the old name and the new one. It sends `RNFR` with the first and, if the
server answers with a code that begins with 3, `RNTO` with the second.

```rexx
answers = .Table~of(('RNFR', '350 and now?'))
ftp = .rxftp~new
ftp~ftpSetUser(.server~new(answers)~address, 'user', 'secret')
say ftp~ftpMkDir('one') ftp~ftpChDir('one') ftp~ftpRmDir('one')
say ftp~ftpDelete('two') ftp~ftpRename('three', 'four')
ftp~ftpLogoff
ftp~ftpSetUser(.server~new~address, 'user', 'secret')
say ftp~ftpRename('three', 'four') ftp~ftpErrno
ftp~ftpLogoff
signal on syntax
ftp~ftpRename('three')
syntax: say condition('o')~code
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
server|USER user
server|PASS secret
server|SYST
server|MKD one
server|CWD one
server|RMD one
0 0 0
server|DELE two
server|RNFR three
server|RNTO four
0 0
server|QUIT
server|USER user
server|PASS secret
server|SYST
server|RNFR three
-1 FTPCOMMAND
server|QUIT
93.901
```

r[pkg.rxftp.ask]
`FtpPwd`, `FtpSys` and `FtpSite` leave one line in `Response`. For `FtpPwd` it is
the current directory, which the server puts in quotes, and without quotes the
text of the reply. For `FtpSys`, the system of the server, and for `FtpSite`,
which takes the command that follows `SITE`, it is the text of the last line of
the reply. `FtpQuote` sends its argument as a command. It answers 0 whatever the
server replies, and `Response` has all lines of the reply with their codes.

```rexx
answers = .Table~of(('PWD', '257 "/home/user" is current'), ('SYST', '215 UNIX Type: L8'))
answers['SITE'] = '214-Commands:' || .String~cr || .String~nl || '214 CHMOD'
answers['STAT'] = '502 not here'
ftp = .rxftp~new
ftp~ftpSetUser(.server~new(answers)~address, 'user', 'secret')
say ftp~ftpPwd ftp~response~toString
say ftp~ftpSys ftp~response~toString
say ftp~ftpSite('help') ftp~response~toString
say ftp~ftpQuote('STAT') ftp~response~toString
say ftp~ftpQuote('SITE help') ftp~response~toString('L', ' | ')
ftp~ftpLogoff
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
server|USER user
server|PASS secret
server|SYST
server|PWD
0 /home/user
server|SYST
0 UNIX Type: L8
server|SITE help
0 CHMOD
server|STAT
0 502 not here
server|SITE help
0 214-Commands: | 214 CHMOD
server|QUIT
```

## Transfers

r[pkg.rxftp.list]
`FtpDir` and `FtpLs` leave the files of a directory in `Response`, one in each
line: `FtpDir` sends `LIST` for a listing with details, `FtpLs` sends `NLST` for
the names. Both take a pattern as an option, which is `./*` where it is left out.
Before it, `FtpDir` sends the option `-aL`, unless the server says that it is a
Windows or OS/2 system, an MVS or a VM. On MVS and VM there is no pattern where
it is left out. Without a session both answer -1, whatever arguments they have.

```rexx
say .rxftp~new~ftpLs('one', 'two')
files = 'a.txt' || '0d0a'x || 'b.txt' || '0d0a'x
do system over 'UNIX Type: L8', 'Windows_NT', 'MVS is the system'
  answers = .Table~of(('SYST', '215' system))
  ftp = .rxftp~new
  ftp~ftpSetUser(.server~new(answers, files)~address, 'user', 'secret')
  say ftp~ftpDir ftp~response~toString('L', ', ')
  say ftp~ftpLs('*.txt') ftp~response~toString('L', ', ')
  say ftp~ftpLs ftp~response~toString('L', ', ')
  ftp~ftpLogoff
end
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
-1
server|USER user
server|PASS secret
server|SYST
server|PASV
server|LIST -aL ./*
0 a.txt, b.txt
server|PASV
server|NLST *.txt
0 a.txt, b.txt
server|PASV
server|NLST ./*
0 a.txt, b.txt
server|QUIT
server|USER user
server|PASS secret
server|SYST
server|PASV
server|LIST ./*
0 a.txt, b.txt
server|PASV
server|NLST *.txt
0 a.txt, b.txt
server|PASV
server|NLST ./*
0 a.txt, b.txt
server|QUIT
server|USER user
server|PASS secret
server|SYST
server|PASV
server|LIST
0 a.txt, b.txt
server|PASV
server|NLST *.txt
0 a.txt, b.txt
server|PASV
server|NLST
0 a.txt, b.txt
server|QUIT
```

r[pkg.rxftp.type]
Files go as `ASCII`, as at first, or as `BINARY`. `FtpGetType` answers which, and
`FtpSetType` changes it. The first letter of its argument decides, in either case,
and another letter than these two raises `SYNTAX 93.914`. As `BINARY` a file
arrives byte for byte. As `ASCII` every line that is sent ends with `'0D0A'x`, the
last one too. A file that is received loses each `'0D'x` if `CR_Remove` is `.true`,
as at first. On Windows it keeps them.

```rexx
name = 'lines.txt'
call charOut name, 'one' || '0a'x || 'two'
call charOut name
ftp = .rxftp~new
ftp~ftpSetUser(.server~new~address, 'user', 'secret')
do type over 'ascii', 'Binary'
  say ftp~ftpSetType(type) ftp~ftpGetType
  say ftp~ftpPut(name, 'copy')
end
ftp~ftpLogoff
call SysFileDelete name
signal on syntax
ftp~ftpSetType('text')
syntax: say condition('o')~code
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
server|USER user
server|PASS secret
server|SYST
server|TYPE A
0 ASCII
server|PASV
server|STOR copy
server got|one<cr><lf>two<cr><lf>
0
server|TYPE I
0 BINARY
server|PASV
server|STOR copy
server got|one<lf>two
0
server|QUIT
93.914
```

r[pkg.rxftp.transfer]
`FtpGet` receives a file and `FtpPut` sends one. Both take the name here, the name
at the server and, as an option, the type of [the transfers](r:pkg.rxftp.type) from
then on, which is a word with a capital `A` or `B` at its beginning. `FtpAppend`
adds the file to the end of the one at the server, and with `FtpPutUnique` the
server chooses a name that it doesn't have yet. `FtpGet` replaces a file of that
name here.

```rexx
name = 'here.txt'
ftp = .rxftp~new
server = .server~new(.Table~new, 'left' || '0d0a'x || 'right' || '0d0a'x)
ftp~ftpSetUser(server~address, 'user', 'secret')
say ftp~ftpGet(name, 'there.txt') chars(name) lineIn(name) lineIn(name)
call stream name, 'c', 'close'
say ftp~ftpPut(name, 'one.txt') ftp~ftpAppend(name, 'two.txt', 'BINARY') ftp~ftpGetType
say ftp~ftpPutUnique(name, 'three.txt')
call SysFileDelete name
say ftp~ftpPut(name, 'four.txt') ftp~ftpErrno
ftp~ftpLogoff
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
server|USER user
server|PASS secret
server|SYST
server|PASV
server|RETR there.txt
0 11 left right
server|PASV
server|STOR one.txt
server got|left<cr><lf>right<cr><lf>
server|TYPE I
server|PASV
server|APPE two.txt
server got|left<lf>right<lf>
0 0 BINARY
server|PASV
server|STOU three.txt
server got|left<lf>right<lf>
0
server|PASV
-1 FTPCOMMAND
server|QUIT
```

r[pkg.rxftp.mode]
The data of a listing and of a file take a connection of their own. The client
opens it in the mode `PASSIVE`, as at first, and the server in the mode `ACTIVE`.
`FtpGetMode` answers the mode. `FtpSetMode` changes it without asking the server,
so it needs no session. The first letter of its argument decides, in either case,
and another letter than these two raises `SYNTAX 93.914`.

```rexx
ftp = .rxftp~new
server = .server~new(.Table~of(('PASV', '500 no'), ('PORT', '500 no')))
ftp~ftpSetUser(server~address, 'user', 'secret')
say ftp~ftpGetMode ftp~ftpLs ftp~ftpErrno
say ftp~ftpSetMode('active') ftp~ftpGetMode ftp~ftpLs ftp~ftpErrno
say ftp~ftpSetMode('P') ftp~ftpGetMode
ftp~ftpLogoff
signal on syntax
ftp~ftpSetMode('either')
syntax: say condition('o')~code
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
server|USER user
server|PASS secret
server|SYST
server|PASV
PASSIVE -1 FTPCOMMAND
server|PORT
0 ACTIVE -1 FTPCOMMAND
0 PASSIVE
server|QUIT
93.914
```

r[pkg.rxftp.mode.active]
In the mode `ACTIVE` the class sends `PORT` with a port that the system chose
because it is free, and it waits there before it sends the command. In the
example the server takes the two ports after the client's own.

```rexx
ftp = .rxftp~new
ftp~ftpSetUser('127.0.0.1:'.server~new~port, 'user', 'secret')
ftp~ftpSetMode('ACTIVE')
do 2
  say ftp~ftpLs ftp~response[1]
end
ftp~ftpLogoff
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server that takes the two ports after the one its client has. */
::class server
::method init
  expose door
  door = self~take(0)
  self~serve
::method port
  expose door
  return door~getSockName~port
::method take
  socket = .Socket~new
  if socket~bind(.InetAddress~new('127.0.0.1', arg(1))) = 0 then socket~listen(1)
  return socket
::method serve unguarded
  expose door
  reply
  peer = door~accept
  taken = .Array~new
  do next = 1 to 2
    taken~append(self~take(peer~getPeerName~port + next))
  end
  client = .StreamSocket~new(peer)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb a',' b',' c',' d',' high',' low
    select
      when verb == 'PORT' then do
        port = high * 256 + low
        client~lineOut('200 ok')
      end
      when verb == 'NLST' then do
        client~lineOut('150 go on')
        data = .Socket~new
        data~connect(.InetAddress~new('127.0.0.1', port))
        data~send('a.txt' || '0d0a'x)
        data~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
  do socket over taken
    socket~close
  end
```

```output
0 a.txt
0 a.txt
```

## The trace

r[pkg.rxftp.trace]
`FtpTrace` turns the display of the commands on, and the next call turns it off.
`FtpTraceLog` takes the name of a file, to which every command and every line of a
reply goes from then on. The file keeps what it has, unless a second argument is
there, an abbreviation of `REPLACE` in either case, which the null string is too.
Another one raises `SYNTAX 93.914`. `FtpAnnotateLog` adds its argument to the log as a line.
`FtpTraceLogoff` ends the log. The display and the log show no password.

```rexx
name = 'ftp.log'
call lineOut name, 'an old line'
call lineOut name
ftp = .rxftp~new
ftp~ftpTrace
say ftp~ftpTraceLog(name, 'Rep') .File~new(name)~length
ftp~ftpSetUser(.server~new~address, 'user', 'secret')
ftp~ftpTrace
ftp~ftpAnnotateLog('that was the login')
ftp~ftpTraceLogoff
ftp~ftpMkDir('a')
do while lines(name) > 0
  say 'log|'lineIn(name)
end
call stream name, 'c', 'close'
call SysFileDelete name
ftp~ftpLogoff
say ftp~ftpTraceLog(name, '')
call SysFileDelete name
signal on syntax
ftp~ftpTraceLog(name, 'replaced')
syntax: say condition('o')~code
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
0 0
USER user
server|USER user
PASS XXXX
server|PASS secret
SYST
server|SYST
server|MKD a
log|220 come in
log|USER user
log|200 ok
log|PASS XXXX
log|200 ok
log|SYST
log|200 ok
log|that was the login
server|QUIT
0
93.914
```

r[pkg.rxftp.trace.account]
The display and the log show no account either, and they hide the argument of a
`PASS` or `ACCT` command in any case, also one that `FtpQuote` sends. Each shows
the command's verb in capitals with `XXXX` in place of the rest; the server gets
the command as it is.

```rexx
name = 'ftp.log'
ftp = .rxftp~new
say ftp~ftpTraceLog(name, 'replace')
say ftp~ftpSetUser(.server~new~address, 'user', 'secret', 'dept 7')
say ftp~ftpQuote('pass other') ftp~ftpQuote('Acct dept 8')
ftp~ftpTraceLogoff
do while lines(name) > 0
  say 'log|'lineIn(name)
end
call stream name, 'c', 'close'
call SysFileDelete name
ftp~ftpLogoff
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent and asks for an account. */
::class server
::method init
  expose door
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method serve unguarded
  expose door
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse upper var line verb .
    say 'server|'line
    if verb == 'PASS' then client~lineOut('332 account')
    else client~lineOut('200 ok')
  end
  client~close
```

```output
0
server|USER user
server|PASS secret
server|ACCT dept 7
server|SYST
0
server|pass other
server|Acct dept 8
0 0
log|220 come in
log|USER user
log|200 ok
log|PASS XXXX
log|332 account
log|ACCT XXXX
log|200 ok
log|SYST
log|200 ok
log|PASS XXXX
log|332 account
log|ACCT XXXX
log|200 ok
server|QUIT
```

r[pkg.rxftp.trace.pswd]
The display and the log hide the passwords of a `SITE PSWD` command too, in any
case, and show it as `SITE PSWD XXXX`.

```rexx
name = 'ftp.log'
ftp = .rxftp~new
say ftp~ftpTraceLog(name, 'replace')
say ftp~ftpSetUser(.server~new~address, 'user', 'secret')
say ftp~ftpQuote('site  Pswd old new')
ftp~ftpTraceLogoff
do while lines(name) > 0
  say 'log|'lineIn(name)
end
call stream name, 'c', 'close'
call SysFileDelete name
ftp~ftpLogoff
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method serve unguarded
  expose door
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse upper var line verb .
    say 'server|'line
    client~lineOut('200 ok')
  end
  client~close
```

```output
0
server|USER user
server|PASS secret
server|SYST
0
server|site  Pswd old new
0
log|220 come in
log|USER user
log|200 ok
log|PASS XXXX
log|200 ok
log|SYST
log|200 ok
log|SITE PSWD XXXX
log|200 ok
server|QUIT
```

r[pkg.rxftp.argument]
An argument that is sent to the server is one line. If it has a carriage return or a
line feed, the method raises `SYNTAX 88.940` and sends nothing, whether there is a
session or not. That holds for each argument of the methods that [send a
command](r:pkg.rxftp.command), of `FtpSetUser`, `FtpSite` and `FtpQuote`, for the
pattern of a [listing](r:pkg.rxftp.list) and for the server's name of a file in a
[transfer](r:pkg.rxftp.transfer).

```rexx
ftp = .rxftp~new
line = 'a' || '0a'x || 'DELE b'
call try 'ftpDelete', line
call try 'ftpRename', 'b', line
call try 'ftpSite', line
call try 'ftpLs', line
call try 'ftpGet', 'here.txt', line
call try 'ftpPut', 'here.txt', 'a' || '0d0a'x
call try 'ftpSetUser', '127.0.0.1', 'user', line
exit
try:
  signal on syntax
  use arg name
  say name ftp~sendWith(name, arg(2, 'A'))
  return
syntax:
  o = condition('o')
  say name o~code o~additional[1] o~additional[3]
  return
::requires "rxftp.cls"
```

```output
ftpDelete 88.940 1 '0A'X
ftpRename 88.940 2 '0A'X
ftpSite 88.940 1 '0A'X
ftpLs 88.940 1 '0A'X
ftpGet 88.940 2 '0A'X
ftpPut 88.940 2 '0D'X
ftpSetUser 88.940 3 '0A'X
```

r[pkg.rxftp.session]
When the server closes the connection, the method answers -1 and the session is over.
After an upload that the server refused the next transfer has its own data. `FtpGet`
leaves the file here as it is when the server refuses to send one. The connection
for data goes to the address of the session, whatever address a reply to `PASV`
names, and in the mode `ACTIVE` only the server can open it. `FtpLogoff` without a
session does nothing.

```rexx
call lineOut 'first.txt', 'first'
call lineOut 'first.txt'
call lineOut 'second.txt', 'second'
call lineOut 'second.txt'
answers = .Table~of(('STOR', '553 no'), ('RETR', '550 no'))
ftp = .rxftp~new
ftp~ftpLogoff
ftp~ftpSetUser(.server~new(answers, 'a.txt')~address, 'user', 'secret')
say ftp~ftpPut('first.txt', 'a') ftp~ftpAppend('second.txt', 'a')
say ftp~ftpGet('first.txt', 'b') lineIn('first.txt')
call stream 'first.txt', 'c', 'close'
ftp~ftpLogoff
do file over 'first.txt', 'second.txt'
  call SysFileDelete file
end
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
server|USER user
server|PASS secret
server|SYST
server|PASV
server|STOR a
server|PASV
server|APPE a
server got|second<cr><lf>
-1 0
server|PASV
server|RETR b
-1 first
server|QUIT
```

r[pkg.rxftp.deviation.263]
In the following cases correxxt's class does what its methods are for and ooRexx's does
not. A line of a reply that ends with a line feed alone is read, where ooRexx's class
waits forever. `FtpAnnotateLog`, which writes its argument to the log as a line, does
nothing without a log, and ooRexx's raises `SYNTAX 97.1`. `FtpPut`, `FtpAppend` and
`FtpPutUnique` answer -1 without a session, and ooRexx's can raise `SYNTAX 93.907` in
the mode `ACTIVE`. An account that is refused gives -1, and with ooRexx 0. The last line of a listing counts also without a line end,
and ooRexx's drops it. A quote in the name of a directory, which the server doubles,
stays in the answer of `FtpPwd`, and ooRexx's cuts the name there. A reply to `PASV`
that has no address gives -1, and ooRexx's raises `SYNTAX 41.1`.

```rexx
answers = .Table~of(('PWD', '257 "/a""b" is current'), ('ACCT', '530 no'))
ftp = .rxftp~new
ftp~ftpAnnotateLog('there is no log')
ftp~ftpSetMode('ACTIVE')
say ftp~ftpPut('here.txt', 'a') ftp~ftpErrno
ftp~ftpSetMode('PASSIVE')
ftp~ftpSetUser(.server~new(answers, 'a.txt')~address, 'user', 'secret')
say ftp~ftpPwd ftp~response[1]
say ftp~ftpLs ftp~response[1]
ftp~ftpLogoff
answers['PASV'] = '227 no address'
say ftp~ftpSetUser(.server~new(answers)~address, 'user', 'secret') ftp~ftpLs ftp~ftpErrno
ftp~ftpLogoff
say ftp~ftpSetUser(.server~new(answers)~address, 'user', 'secret', 'dept 7') ftp~ftpErrno
ftp~ftpLogoff
::requires "rxftp.cls"
::requires "streamsocket.cls"

/* A server for one session, which shows what it is sent. */
::class server
::method init
  expose door answers data
  use arg answers = (.Table~new), data = ''
  door = self~listen
  self~serve
::method address
  expose door
  return '127.0.0.1:'door~getSockName~port
::method listen
  door = .Socket~new
  door~bind(.InetAddress~new('127.0.0.1', 0))
  door~listen(1)
  return door
::method serve unguarded
  expose door answers data
  transfers = .array~of('LIST', 'NLST', 'RETR', 'APPE', 'STOR', 'STOU')
  reply
  client = .StreamSocket~new(door~accept)
  client~lineOut('220 come in')
  verb = ''
  do label session while verb \== 'QUIT'
    line = client~lineIn
    if client~state \== 'READY' then leave session
    parse var line verb .
    if verb == 'PORT' then parse var line line a',' b',' c',' d',' high',' low
    say 'server|'line
    select
      when answers~hasIndex(verb) then do
        client~lineOut(answers[verb])
        if transfers~hasItem(verb) then wait~accept~~close
      end
      when verb == 'PORT' then do
        wait = .nil
        client~lineOut('200 ok')
      end
      when verb == 'PASV' then do
        wait = self~listen
        port = wait~getSockName~port
        client~lineOut('227 ok (127,0,0,1,'port % 256','port // 256')')
      end
      when transfers~hasItem(verb) then do
        client~lineOut('150 go on')
        if wait \== .nil then peer = wait~accept
        else do
          peer = .Socket~new
          peer~connect(.InetAddress~new(a || '.' || b || '.' || c || '.' || d, high * 256 + low))
        end
        if transfers~index(verb) < 4 then peer~send(data)
        else do
          data = ''
          do until piece == '' | piece == .nil
            piece = peer~recv(1000)
            if piece \== .nil then data = data || piece
          end
          say 'server got|'data~changeStr('0d'x, '<cr>')~changeStr('0a'x, '<lf>')
        end
        peer~close
        client~lineOut('226 done')
      end
      otherwise client~lineOut('200 ok')
    end
  end
  client~close
```

```output
-1 FTPCOMMAND
server|USER user
server|PASS secret
server|SYST
server|PWD
0 /a"b
server|PASV
server|NLST ./*
0 a.txt
server|QUIT
server|USER user
server|PASS secret
server|SYST
server|PASV
0 -1 FTPCOMMAND
server|QUIT
server|USER user
server|PASS secret
server|ACCT dept 7
-1 FTPLOGIN
server|QUIT
```
