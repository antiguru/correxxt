/*----------------------------------------------------------------------------*/
/* rxftp.cls: a client of an FTP server (RFC 959).                            */
/*                                                                            */
/* Written for this crate from the package's documented behaviour; its line   */
/* numbers are its own (Deviation 89).                                        */
/*----------------------------------------------------------------------------*/

::requires 'rxsock' LIBRARY

/* control: the socket of the session, or '' without one; arrived: what came  */
/* from it and is not used yet; system: what SYST answered; ascii, passive,   */
/* tracing: how to transfer and whether to show commands; log: the name of    */
/* the trace log, or ''.                                                      */
::class 'rxftp' public

::attribute cmdResponse
::attribute cr_remove unguarded
::attribute debug unguarded
::attribute ftpErrno
::attribute response
::attribute bufSize get unguarded
::attribute bufSize set
  expose bufSize
  use strict arg size
  if \size~dataType('W') then raise syntax 93.906 array (1, size)
  if size < 0 then raise syntax 93.906 array (1, size)
  bufSize = size

::method init
  self~startOver

::method startOver private
  expose control arrived system ascii passive tracing log bufSize -
    cmdResponse cr_remove debug ftpErrno response
  control = ''
  arrived = ''
  system = ''
  ascii = .true
  passive = .true
  tracing = .false
  log = ''
  bufSize = 4096
  cmdResponse = .Array~new
  cr_remove = .true
  debug = .false
  ftpErrno = ''
  response = .nil

/*----------------------------------------------------------------------------*/
/* The session                                                                */
/*----------------------------------------------------------------------------*/

::method ftpSetUser
  expose control ftpErrno
  use strict arg host, user = 'anonymous', password = 'anonymous@', -
    account = .nil
  self~oneLine(host, user, password, account)
  if host~request('String') == .nil then raise syntax 88.909 array ('host')
  self~begin
  ftpErrno = ''
  if control \== '' then return self~fail('FTPCOMMAND')
  parse value host~string with name ':' service
  if service == '' then service = 21
  if \service~dataType('W') then return self~fail('FTPCOMMAND')
  if name == '' then return self~fail('FTPHOST')
  if SockGetHostByName(name, 'found.') \== 1 then return self~fail('FTPHOST')
  socket = SockSocket('AF_INET', 'SOCK_STREAM', 0)
  if socket < 0 then return self~fail('FTPSOCKET')
  self~tell('connecting to' found.addr 'port' service)
  server.family = 'AF_INET'
  server.addr = found.addr
  server.port = service
  if SockConnect(socket, 'server.') \== 0 then do
    call SockClose socket
    return self~fail('FTPCONNECT')
  end
  control = socket
  if \self~reply~startsWith('2') then return self~fail('FTPCONNECT')
  if \self~ask('USER' user, '23') then return self~fail('FTPLOGIN')
  code = self~send('PASS' password)
  /* 332 asks for an account.                                                 */
  if '23'~pos(code~left(1)) = 0 | (code == 332 & account == .nil) then do
    self~ftpLogoff
    return self~fail('FTPLOGIN')
  end
  if account \== .nil then
    if \self~ask('ACCT' account, '2') then return self~fail('FTPLOGIN')
  /* A server that does not tell its system can be used all the same.         */
  self~askSystem
  if control == '' then return -1
  return 0

::method ftpLogoff
  expose control
  use strict arg
  if control \== '' then self~send('QUIT')
  self~disconnect
  self~startOver
  return 0

/*----------------------------------------------------------------------------*/
/* Commands of one line                                                       */
/*----------------------------------------------------------------------------*/

::method ftpChDir
  use strict arg directory
  self~oneLine(directory)
  return self~simple('CWD' directory)

::method ftpMkDir
  use strict arg directory
  self~oneLine(directory)
  return self~simple('MKD' directory)

::method ftpRmDir
  use strict arg directory
  self~oneLine(directory)
  return self~simple('RMD' directory)

::method ftpDelete
  use strict arg file
  self~oneLine(file)
  self~begin
  return self~simple('DELE' file)

::method ftpRename
  use strict arg old, new
  self~oneLine(old, new)
  self~begin
  if \self~isReady then return -1
  if \self~ask('RNFR' old, '3') then return self~fail('FTPCOMMAND')
  if \self~ask('RNTO' new, '2') then return self~fail('FTPCOMMAND')
  return 0

::method ftpPwd
  expose last response
  use strict arg
  self~begin
  if self~simple('PWD') \= 0 then return -1
  text = last~substr(5)
  /* A quote in a name is doubled.                                            */
  if text~pos('"') > 0 then do
    parse var text '"' name '"' text
    do while text~startsWith('"')
      parse var text '"' more '"' text
      name = name'"'more
    end
    text = name
  end
  response = .Array~of(text)
  return 0

::method ftpSys
  use strict arg
  self~begin
  if \self~isReady then return -1
  return self~askSystem

::method ftpSite
  expose last response
  use strict arg command
  self~oneLine(command)
  self~begin
  if self~simple('SITE' command) \= 0 then return -1
  response = .Array~of(last~substr(5))
  return 0

/* Any answer of the server will do here.                                     */
::method ftpQuote
  expose lines response
  use strict arg command
  self~oneLine(command)
  if \self~isReady then return -1
  if self~send(command) == '' then return self~fail('FTPCOMMAND')
  response = lines
  return 0

/*----------------------------------------------------------------------------*/
/* How to transfer                                                            */
/*----------------------------------------------------------------------------*/

::method ftpGetType
  expose ascii
  use strict arg
  self~begin
  if ascii then return 'ASCII'
  return 'BINARY'

::method ftpSetType
  use strict arg type
  letter = type~left(1)~upper
  if 'AB'~pos(letter) = 0 then raise syntax 93.914 array (1, 'ASCII, BINARY', type)
  if \self~isReady then return -1
  return self~setType(letter == 'A')

::method ftpGetMode
  expose passive ftpErrno
  use strict arg
  self~begin
  if \passive then return 'ACTIVE'
  ftpErrno = ''
  return 'PASSIVE'

::method ftpSetMode
  expose passive ftpErrno
  use strict arg mode
  letter = mode~left(1)~upper
  if 'AP'~pos(letter) = 0 then raise syntax 93.914 array (1, 'ACTIVE, PASSIVE', mode)
  self~begin
  ftpErrno = ''
  passive = letter == 'P'
  return 0

::method setType private
  expose ascii
  use arg wanted
  if wanted then letter = 'A'
  else letter = 'I'
  if \self~ask('TYPE' letter, '2') then return self~fail('FTPCOMMAND')
  ascii = wanted
  self~begin
  return 0

/*----------------------------------------------------------------------------*/
/* Transfers                                                                  */
/*----------------------------------------------------------------------------*/

::method ftpGet
  expose ascii cr_remove
  use strict arg local, remote, mode = .nil
  self~oneLine(, remote)
  self~checkMode(mode)
  if \self~isReady then return -1
  if \self~useMode(mode) then return -1
  self~begin
  if \self~prepareData then return self~fail('FTPCOMMAND')
  if \self~startData('RETR' remote) then return self~fail('FTPCOMMAND')
  /* The file here is replaced only now that the server has one to send.      */
  file = .Stream~new(local)
  good = file~open('write replace')~startsWith('READY')
  if good then do
    /* The lines of the server end with '0D0A'x.                              */
    parse source system .
    strip = ascii & cr_remove \== .false & \system~startsWith('Windows')
    do forever
      piece = self~receive
      if piece == .nil then good = .false
      if piece == .nil | piece == '' then leave
      if strip then piece = piece~changeStr('0d'x, '')
      if file~charOut(piece) \= 0 then good = .false
    end
    file~close
  end
  good = self~endData & good
  if good then return 0
  return self~fail('FTPCOMMAND')

::method ftpPut
  use strict arg local, remote, mode = .nil
  return self~upload('STOR', local, remote, mode)

::method ftpPutUnique
  use strict arg local, remote, mode = .nil
  return self~upload('STOU', local, remote, mode)

::method ftpAppend
  use strict arg local, remote, mode = .nil
  return self~upload('APPE', local, remote, mode)

::method upload private
  expose ascii bufSize
  use arg command, local, remote, mode
  self~oneLine(, remote)
  self~checkMode(mode)
  if \self~isReady then return -1
  if \self~useMode(mode) then return -1
  self~begin
  if \self~prepareData then return self~fail('FTPCOMMAND')
  file = .Stream~new(local)
  if \file~open('read')~startsWith('READY') then return self~giveUp
  if \self~startData(command remote) then do
    file~close
    return self~fail('FTPCOMMAND')
  end
  good = .true
  held = ''
  ended = .true
  do while good, file~chars > 0
    piece = file~charIn(, max(bufSize, 1))
    if ascii then do
      /* Every line is sent with '0D0A'x at its end. A '0D'x at the end of a  */
      /* piece is held until the next piece is there.                         */
      piece = held || piece
      held = ''
      if piece~endsWith('0d'x) then do
        held = '0d'x
        piece = piece~left(piece~length - 1)
      end
      if piece \== '' then ended = piece~endsWith('0a'x)
      piece = piece~changeStr('0d0a'x, '0a'x)~changeStr('0a'x, '0d0a'x)
    end
    good = self~transmit(piece)
  end
  if ascii, held \== '' | \ended then good = good & self~transmit(held'0d0a'x)
  file~close
  good = self~endData & good
  if good then return 0
  return self~fail('FTPCOMMAND')

::method ftpDir
  expose control
  /* Without a session it fails whatever the arguments are.                   */
  if control \== '' then use strict arg pattern = .nil
  else use arg pattern = .nil
  return self~list('LIST', pattern)

::method ftpLs
  expose control
  /* Without a session it fails whatever the arguments are.                   */
  if control \== '' then use strict arg pattern = .nil
  else use arg pattern = .nil
  return self~list('NLST', pattern)

/* The lines a server lists are the response. Hosts whose files have no       */
/* directories list all of them without a pattern.                            */
::method list private
  expose system response
  use arg command, pattern
  self~oneLine(pattern)
  self~begin
  if \self~isReady then return -1
  if system == '' then
    if self~askSystem \= 0 then return -1
    else response = .Array~new
  name = system~upper
  isHost = name~contains('MVS') | (name~startsWith('VM') & \name~startsWith('VMS'))
  if command == 'LIST', \isHost, \name~contains('WIN'), \name~contains('OS/2') then
    command = command '-aL'
  if pattern == .nil, isHost then nop
  else if pattern == .nil then command = command './*'
  else command = command pattern
  if \self~prepareData then return self~fail('FTPCOMMAND')
  if \self~startData(command) then return self~fail('FTPCOMMAND')
  text = .MutableBuffer~new
  good = .true
  do forever
    piece = self~receive
    if piece == .nil then good = .false
    if piece == .nil | piece == '' then leave
    text~append(piece)
  end
  if \(self~endData & good) then return self~fail('FTPCOMMAND')
  response = text~string~changeStr('0d0a'x, '0a'x)~makeArray('0a'x)
  return 0

/*----------------------------------------------------------------------------*/
/* The trace                                                                  */
/*----------------------------------------------------------------------------*/

/* A second call turns the display off again.                                 */
::method ftpTrace
  expose tracing
  use strict arg
  self~begin
  tracing = \tracing
  return 0

::method ftpTraceLog
  expose log
  use strict arg name, replace = .nil
  how = 'append'
  if replace \== .nil then do
    if \'REPLACE'~abbrev(replace~upper) then
      raise syntax 93.914 array (2, 'REPLACE', replace)
    how = 'replace'
  end
  self~begin
  file = .Stream~new(name)
  if \file~open('write' how)~startsWith('READY') then return self~fail('FTPCOMMAND')
  file~close
  log = name
  return 0

::method ftpTraceLogoff
  expose log
  use strict arg
  self~begin
  log = ''
  return 0

::method ftpAnnotateLog
  use strict arg line = .nil
  if line \== .nil then self~record(line)

::method ftpVersion
  expose ftpErrno
  use strict arg
  self~begin
  ftpErrno = ''
  return '4.3.0'

/* Writes a line to the log. Others can read it at once.                      */
::method record private
  expose log
  use arg line
  if log == '' then return
  .Stream~new(log)~~open('write append')~~lineOut(line)~close

::method tell private
  expose debug
  if debug \== .false then say 'FTP:' arg(1)

/*----------------------------------------------------------------------------*/
/* Commands and replies                                                       */
/*----------------------------------------------------------------------------*/

/* Without an answer of its own a method leaves an empty response.            */
::method begin private
  expose response
  response = .Array~new

::method fail private
  expose ftpErrno
  use arg ftpErrno
  return -1

::method isReady private
  expose control ftpErrno
  ftpErrno = ''
  if control \== '' then return .true
  self~fail('FTPCOMMAND')
  return .false

/* A command that fails leaves the response of the one before.                */
::method simple private
  use arg command
  if \self~isReady then return -1
  if \self~ask(command, '2') then return self~fail('FTPCOMMAND')
  self~begin
  return 0

::method askSystem private
  expose last system response
  if \self~ask('SYST', '2') then return self~fail('FTPCOMMAND')
  system = last~substr(5)
  response = .Array~of(system)
  return 0

/* Sends a command; answers whether its reply begins with one of the digits.  */
::method ask private
  use arg command, digits
  code = self~send(command)
  return code \== '' & digits~pos(code~left(1)) > 0

/* Refuses the arguments of a method that go to the server, given at their    */
/* positions, if one has a line end: the server would take what follows for a */
/* command of its own.                                                        */
::method oneLine private
  do position = 1 to arg()
    if arg(position, 'O') then iterate
    text = arg(position)~string
    at = text~verify('0d0a'x, 'M')
    if at > 0 then raise syntax 88.940 array (position, -
      'a carriage return or a line feed', "'"text~subChar(at)~c2x"'X")
  end

/* Sends a command; answers the code of the reply, or '' without one.         */
::method send private
  expose control tracing cmdResponse
  use arg command
  shown = command
  -- The verb in any case, as a server takes it: the account is as secret as
  -- the password, and ftpQuote passes a command as the program spells it.
  -- SITE PSWD, where a server has it, carries the old and the new password.
  verb = command~word(1)
  if verb~upper == 'PASS' | verb~upper == 'ACCT' then shown = verb 'XXXX'
  else if verb~upper == 'SITE' & command~word(2)~upper == 'PSWD' then
    shown = verb command~word(2) 'XXXX'
  cmdResponse~append(command)
  self~record(shown)
  self~tell('sending' shown)
  if tracing then say shown
  if self~transmit(command'0d0a'x, control) then return self~reply
  self~disconnect
  return ''

/* Reads a reply. lines has all of it, and last the line that ends it: the    */
/* first one that has a blank, not a hyphen, after the code of the first.     */
::method reply private
  expose lines last
  lines = .Array~new
  last = self~line
  if last == .nil then return ''
  code = last~left(3)
  if last~substr(4, 1) == '-' then
    do until last~left(4) == code' '
      last = self~line
      if last == .nil then return ''
    end
  return code

/* The next line of a reply. Without one the session is over.                 */
::method line private
  expose control arrived bufSize lines cmdResponse
  if arrived~pos('0a'x) = 0 then do
    /* Only what is new is searched, for a line can be long.                  */
    text = .MutableBuffer~new(arrived)
    do until piece~pos('0a'x) > 0
      got = SockRecv(control, 'piece', max(bufSize, 1))
      if got <= 0 then do
        self~disconnect
        return .nil
      end
      self~tell('received' got 'bytes')
      text~append(piece)
    end
    arrived = text~string
  end
  parse var arrived line '0a'x arrived
  line = line~strip('T', '0d'x)
  lines~append(line)
  cmdResponse~append(line)
  self~record(line)
  return line

::method disconnect private
  expose control arrived
  if control \== '' then call SockClose control
  control = ''
  arrived = ''

/*----------------------------------------------------------------------------*/
/* The connection for data                                                    */
/*----------------------------------------------------------------------------*/

::method checkMode private
  use arg mode
  if mode \== .nil, 'AB'~pos(mode~left(1)) = 0 then
    raise syntax 93.914 array (3, 'ASCII, BINARY', mode)

::method useMode private
  expose ascii
  use arg mode
  if mode == .nil then return .true
  if ascii == mode~startsWith('A') then return .true
  return self~setType(mode~startsWith('A')) = 0

/* Agrees on an address with the server. data is then the socket that is      */
/* connected to it, or that waits for it to connect. Of the address that the  */
/* server names only the port counts, so that no other host gets the data.    */
::method prepareData private
  expose control passive data last
  if passive then do
    if self~send('PASV') \== 227 then return .false
    parse var last '(' a ',' b ',' c ',' d ',' high ',' low ')'
    do part over .Array~of(a, b, c, d, high, low)
      if \part~dataType('W') then return .false
    end
    if SockGetPeerName(control, 'to.') \== 0 then return .false
    to.port = high * 256 + low
    data = SockSocket('AF_INET', 'SOCK_STREAM', 0)
    if data < 0 then return .false
    self~tell('connecting to' to.addr 'port' to.port 'for data')
    if SockConnect(data, 'to.') == 0 then return .true
  end
  else do
    data = SockSocket('AF_INET', 'SOCK_STREAM', 0)
    if data < 0 then return .false
    call SockGetSockName control, 'here.'
    here.port = 0
    if SockBind(data, 'here.') == 0, SockListen(data, 1) == 0 then do
      call SockGetSockName data, 'here.'
      address = here.addr~translate(',', '.')
      if self~ask('PORT' address','here.port % 256','here.port // 256, '2') then
        return .true
    end
  end
  call SockClose data
  return .false

/* Sends the command of a transfer; answers whether data can flow.            */
::method startData private
  expose control arrived passive data
  use arg command
  if self~ask(command, '1') then do
    if passive then return .true
    call SockGetPeerName control, 'server.'
    do forever
      /* The server may say that it cannot connect instead of doing it, and   */
      /* that line may be here already.                                       */
      ready.0 = 2
      ready.1 = data
      ready.2 = control
      if arrived == '' then found = SockSelect('ready.', '', '')
      else found = SockSelect('ready.', '', '', 0)
      if found <= 0 | ready.1 \== data then leave
      caller = SockAccept(data)
      if caller < 0 then leave
      /* Any host can connect, but only the server gets or sends data.        */
      if SockGetPeerName(caller, 'peer.') == 0, peer.addr == server.addr then do
        call SockClose data
        data = caller
        return .true
      end
      call SockClose caller
    end
    self~reply
  end
  call SockClose data
  return .false

/* Closes the connection for data; answers whether the server is content.     */
::method endData private
  expose data
  call SockClose data
  return self~reply~startsWith('2')

::method giveUp private
  expose data
  call SockClose data
  return self~fail('FTPCOMMAND')

/* What came next, '' at the end, or .nil after an error.                     */
::method receive private
  expose data bufSize
  got = SockRecv(data, 'piece', max(bufSize, 1))
  if got < 0 then return .nil
  if got = 0 then return ''
  self~tell('received' got 'bytes of data')
  return piece

::method transmit private
  expose data
  use arg text, socket = (data)
  do while text \== ''
    sent = SockSend(socket, text)
    if sent <= 0 then return .false
    text = text~substr(sent + 1)
  end
  return .true
