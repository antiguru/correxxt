/*----------------------------------------------------------------------------*/
/* socket.cls: the Socket, InetAddress and HostInfo classes over rxsock.      */
/*                                                                            */
/* Written for this crate from the extension's documented behaviour;          */
/* its line numbers are its own (Deviation 89).                               */
/*----------------------------------------------------------------------------*/

::requires 'rxsock' LIBRARY

/* The option names getOption and setOption accept, in the description's     */
/* order, which is the order a 93.914 lists them in.                          */
::routine optionNames
  return 'SO_DEBUG SO_REUSEADDR SO_TYPE SO_ERROR SO_DONTROUTE SO_BROADCAST' -
    'SO_SNDBUF SO_RCVBUF SO_KEEPALIVE SO_OOBINLINE SO_LINGER SO_RCVLOWAT' -
    'SO_SNDLOWAT SO_RCVTIMEO SO_SNDTIMEO SO_USELOOPBACK'

/* The allowed values of a 93.914, one per line.                              */
::routine allowed
  use arg words
  return words~space(1)~changeStr(' ', '0a'x)

/* The name of an address family number; other numbers stay numbers.         */
::routine familyName
  use arg number
  names = .directory~new
  names[0] = 'AF_UNSPEC';    names[1] = 'AF_LOCAL';     names[2] = 'AF_INET'
  names[3] = 'AF_AX25';      names[4] = 'AF_IPX';       names[5] = 'AF_APPLETALK'
  names[6] = 'AF_NETROM';    names[7] = 'AF_BRIDGE';    names[8] = 'AF_ATMPVC'
  names[9] = 'AF_X25';       names[10] = 'AF_INET6';    names[11] = 'AF_ROSE'
  names[12] = 'AF_DECnet';   names[13] = 'AF_NETBEUI';  names[14] = 'AF_SECURITY'
  names[15] = 'AF_KEY';      names[16] = 'AF_NETLINK';  names[17] = 'AF_PACKET'
  names[18] = 'AF_ASH';      names[19] = 'AF_ECONET';   names[20] = 'AF_ATMSVC'
  names[22] = 'AF_SNA';      names[23] = 'AF_IRDA';     names[24] = 'AF_PPPOX'
  names[25] = 'AF_WANPIPE';  names[31] = 'AF_BLUETOOTH'
  if names~hasIndex(number) then return names[number]
  return number

/* A new InetAddress from an address stem rxsock filled.                      */
::routine addressOf
  use arg stem.
  return .InetAddress~new(stem.!addr, stem.!port, familyName(stem.!family))


::class 'Socket' public

::method gethostbyname class
  use strict arg name
  return .HostInfo~new(name)

::method gethostbyaddr class
  use strict arg addr
  return .HostInfo~new(addr)

::method gethostid class
  use strict arg
  return SockGetHostId()

::method gethostname class
  use strict arg
  return SockGetHostName()

/* The methods that can wait and those that only ask are unguarded, so that    */
/* one activity can use or close the socket while another waits in a call on  */
/* it. CLOSE is guarded, so that of two closes at once only one gets the      */
/* descriptor, whose number may soon be that of another socket.               */

/* The object's errno: what the last rxsock call it made set.                 */
::attribute errno get unguarded

::method init
  expose socket errno
  errno = 0
  /* A refused socket holds no descriptor, so that its uninit closes none.    */
  socket = -1
  if arg() = 1 & arg(1, 'E') then do
    use arg descriptor
    if \datatype(descriptor, 'W') then
      raise syntax 88.905 array('socket', descriptor)
    if descriptor <= 0 then
      raise syntax 88.905 array('socket', descriptor)
    socket = descriptor
    return
  end
  use strict arg domain = 'AF_INET', type = 'SOCK_STREAM', protocol = 0
  domain = domain~upper
  type = type~upper
  protocol = protocol~upper
  if domain \== 'AF_INET' then
    raise syntax 93.914 array('domain', 'AF_INET', domain)
  if wordpos(type, 'SOCK_STREAM SOCK_DGRAM SOCK_RAW') = 0 then
    raise syntax 93.914 array('type', allowed('SOCK_STREAM SOCK_DGRAM SOCK_RAW'), type)
  if wordpos(protocol, '0 IPPROTO_UDP IPPROTO_TCP') = 0 then
    raise syntax 93.914 array('protocol', allowed('0 IPPROTO_UDP IPPROTO_TCP'), protocol)
  socket = SockSocket(domain, type, protocol)

::method string unguarded
  expose socket
  return socket

::method accept unguarded
  expose socket errno
  use strict arg
  accepted = SockAccept(socket)
  if accepted = -1 then return .nil
  return .Socket~new(accepted)

::method bind
  expose socket errno
  use strict arg hostaddr
  if \hostaddr~isA(.InetAddress) then
    raise syntax 88.914 array('hostaddr', 'INETADDRESS')
  address. = hostaddr~makeStem
  return SockBind(socket, 'address.!')

::method connect unguarded
  expose socket errno
  use strict arg hostaddr
  if \hostaddr~isA(.InetAddress) then
    raise syntax 88.914 array('hostaddr', 'INETADDRESS')
  address. = hostaddr~makeStem
  return SockConnect(socket, 'address.!')

::method close
  expose socket errno
  use strict arg
  number = socket
  socket = -1
  call SockShutDown number, 2
  return SockClose(number)

::method getOption unguarded
  expose socket errno
  use strict arg name
  name = name~upper
  if wordpos(name, optionNames()) = 0 then
    raise syntax 93.914 array(1, allowed(optionNames()), name)
  if SockGetSockOpt(socket, 'SOL_SOCKET', name, 'value') = -1 then return .nil
  return value

::method setOption
  expose socket errno
  use strict arg name, value
  name = name~upper
  if wordpos(name, optionNames()) = 0 then
    raise syntax 93.914 array(1, allowed(optionNames()), name)
  if name \== 'SO_LINGER' & \datatype(value, 'W') then
    raise syntax 93.907 array(2, value)
  if SockSetSockOpt(socket, 'SOL_SOCKET', name, value) = -1 then return .nil
  return 0

::method getPeerName unguarded
  expose socket errno
  use strict arg
  if SockGetPeerName(socket, 'address.!') = -1 then return .nil
  return addressOf(address.)

::method getSockName unguarded
  expose socket errno
  use strict arg
  if SockGetSockName(socket, 'address.!') = -1 then return .nil
  return addressOf(address.)

/* FIONREAD answers the count, which goes to a variable of this method's,    */
/* and ignores data; any other command answers 0.                             */
::method ioctl
  expose socket errno
  use strict arg cmd, data
  if cmd~upper == 'FIONREAD' then do
    if SockIoctl(socket, cmd, 'count') = -1 then return .nil
    return count
  end
  if SockIoctl(socket, cmd, data) = -1 then return .nil
  return 0

::method listen
  expose socket errno
  use strict arg backlog
  if \datatype(backlog, 'W') then
    raise syntax 88.904 array('backlog', backlog)
  if backlog < 0 then
    raise syntax 88.904 array('backlog', backlog)
  return SockListen(socket, backlog)

::method recv unguarded
  expose socket errno
  use strict arg length
  if \datatype(length, 'W') then
    raise syntax 88.911 array('length', length)
  if length < 0 then
    raise syntax 88.911 array('length', length)
  if SockRecv(socket, 'data', length) = -1 then return .nil
  return data

::method recvFrom unguarded
  expose socket errno
  use strict arg length, address
  if \datatype(length, 'W') then
    raise syntax 88.905 array('length', length)
  if length <= 0 then
    raise syntax 88.905 array('length', length)
  if \address~isA(.InetAddress) then
    raise syntax 88.914 array('address', 'INETADDRESS')
  if SockRecvFrom(socket, 'data', length, 'from.!') = -1 then return .nil
  address~family = familyName(from.!family)
  address~address = from.!addr
  address~port = from.!port
  return data

/* Each Array keeps those of its own instances that are ready, in its order, */
/* and all three are empty when none is.                                      */
::method select unguarded
  expose errno
  use strict arg reads, writes, excepts, timeout
  sets = .array~of(reads, writes, excepts)
  names = .array~of('reads', 'writes', 'excepts')
  do i = 1 to 3
    if \sets[i]~isA(.Array) then
      raise syntax 88.914 array(names[i], 'Array')
  end
  r.0 = reads~items
  do i = 1 to r.0
    r.i = reads[i]~string
  end
  w.0 = writes~items
  do i = 1 to w.0
    w.i = writes[i]~string
  end
  e.0 = excepts~items
  do i = 1 to e.0
    e.i = excepts[i]~string
  end
  ready = SockSelect('r.', 'w.', 'e.', timeout)
  if ready = -1 then return .nil
  if ready = 0 then do
    r.0 = 0
    w.0 = 0
    e.0 = 0
  end
  call keepReady reads, r.
  call keepReady writes, w.
  call keepReady excepts, e.
  return ready

::method send unguarded
  expose socket errno
  use strict arg data
  return SockSend(socket, data)

::method uninit
  expose socket
  if socket \= -1 then do
    call SockShutDown socket, 2
    call SockClose socket
    socket = -1
  end


/* Empties sockets and appends again those of its items whose descriptor     */
/* the stem lists.                                                            */
::routine keepReady
  use arg sockets, ready.
  listed = .set~new
  do i = 1 to ready.0
    listed~put(ready.i)
  end
  given = sockets~allItems
  sockets~empty
  do socket over given
    if listed~hasIndex(socket~string) then sockets~append(socket)
  end


::class InetAddress public

::attribute address get
::attribute port get
::attribute family get

::method init
  use strict arg address, port, family = 'AF_INET'
  self~address = address
  self~port = port
  self~family = family

::method 'address='
  expose address
  use strict arg value
  if value~upper \== 'INADDR_ANY' then do
    if SockGetHostByName(value, 'host.!') then value = host.!addr
    if value~verify('0123456789.') \= 0 then
      raise syntax 93.953 array(1, 'dotted decimal internet address')
  end
  address = value

::method 'port='
  expose port
  use strict arg value
  if \datatype(value, 'W') then
    raise syntax 88.907 array('port', 0, 65535, value)
  if value < 0 | value > 65535 then
    raise syntax 88.907 array('port', 0, 65535, value)
  port = value

::method 'family='
  expose family
  use strict arg value
  value = value~upper
  if value \== 'AF_INET' then
    raise syntax 93.914 array('family', 'AF_INET', value)
  family = value

::method makeStem
  expose address port family
  stem. = .stem~new
  stem.!addr = address
  stem.!family = family
  stem.!port = port
  return stem.


::class HostInfo public

::attribute name get
::attribute address get
::attribute addr get
::attribute alias get

::method init
  expose name address addr alias
  use strict arg name
  if name = '' then
    raise syntax 93.901 array(1)
  /* A host that is not known keeps the name given, an empty address and    */
  /* empty Arrays; a known one takes its own name.                            */
  hostinfo.!addr.0 = 0
  hostinfo.!alias.0 = 0
  if name~verify('0123456789.') = 0 then
    known = SockGetHostByAddr(name, 'hostinfo.!')
  else
    known = SockGetHostByName(name, 'hostinfo.!')
  address = ''
  if known = 1 then do
    name = hostinfo.!name
    address = hostinfo.!addr
  end
  addr = .array~new
  do i = 1 to hostinfo.!addr.0
    addr~append(hostinfo.!addr.i)
  end
  alias = .array~new
  do i = 1 to hostinfo.!alias.0
    alias~append(hostinfo.!alias.i)
  end

::method makeStem
  expose name address addr alias
  stem. = .stem~new
  stem.!name = name
  stem.!addr = address
  stem.!addrtype = 'AF_INET'
  stem.!addr.0 = addr~items
  do i = 1 to addr~items
    stem.!addr.i = addr[i]
  end
  stem.!alias.0 = alias~items
  do i = 1 to alias~items
    stem.!alias.i = alias[i]
  end
  return stem.
