/* oosockets.cls: TCP and UDP sockets, names, addresses and interfaces, over
   the oosockets library's native methods, written for this interpreter from
   the package's documented behaviour.

   Network's methods are the library's, unguarded, so that a lookup waiting
   in one activity holds up no other activity's call of Network. A
   NetworkInterface is made by Network's interfaces, which sets its object
   variables.

   The socket classes' methods are the library's too, every one unguarded:
   one activity reads a socket while another writes to it or closes it. A
   socket's state is the library's, kept with the object.

   A Datagram holds what a receive took: the library sets its object
   variables, and a program can make one with new.

   A DNSRecord is made by Network's lookup, which sets its object
   variables; those that are not of the record's type stay .nil. */

::class Network public

::method resolve class unguarded external "LIBRARY oosockets Network_resolve"
::method canonicalName class unguarded external "LIBRARY oosockets Network_canonicalName"
::method hostName class unguarded external "LIBRARY oosockets Network_hostName"
::method localHostName class unguarded external "LIBRARY oosockets Network_localHostName"
::method localAddresses class unguarded external "LIBRARY oosockets Network_localAddresses"
::method interfaces class unguarded external "LIBRARY oosockets Network_interfaces"
::method lookupTimeout class unguarded external "LIBRARY oosockets Network_lookupTimeout"
::method "lookupTimeout=" class unguarded external "LIBRARY oosockets Network_setLookupTimeout"
::method lookup class unguarded external "LIBRARY oosockets Network_lookup"
::method nameServers class unguarded external "LIBRARY oosockets Network_nameServers"
::method "nameServers=" class unguarded external "LIBRARY oosockets Network_setNameServers"
::method nameServerTimeout class unguarded external "LIBRARY oosockets Network_nameServerTimeout"
::method "nameServerTimeout=" class unguarded external "LIBRARY oosockets Network_setNameServerTimeout"
::method nameServerAttempts class unguarded external "LIBRARY oosockets Network_nameServerAttempts"
::method "nameServerAttempts=" class unguarded external "LIBRARY oosockets Network_setNameServerAttempts"
::method select class unguarded external "LIBRARY oosockets Network_select"


::class TCPSocket public subclass InputOutputStream

::method init unguarded external "LIBRARY oosockets TCPSocket_init"
::method lineIn unguarded external "LIBRARY oosockets TCPSocket_lineIn"
::method charIn unguarded external "LIBRARY oosockets TCPSocket_charIn"
::method read unguarded external "LIBRARY oosockets TCPSocket_read"
::method peek unguarded external "LIBRARY oosockets TCPSocket_peek"
::method lineOut unguarded external "LIBRARY oosockets TCPSocket_lineOut"
::method say unguarded external "LIBRARY oosockets TCPSocket_say"
::method charOut unguarded external "LIBRARY oosockets TCPSocket_charOut"
::method flush unguarded external "LIBRARY oosockets TCPSocket_flush"
::method close unguarded external "LIBRARY oosockets TCPSocket_close"
::method abort unguarded external "LIBRARY oosockets TCPSocket_abort"
::method shutdownInput unguarded external "LIBRARY oosockets TCPSocket_shutdownInput"
::method shutdownOutput unguarded external "LIBRARY oosockets TCPSocket_shutdownOutput"
::method chars unguarded external "LIBRARY oosockets TCPSocket_chars"
::method lines unguarded external "LIBRARY oosockets TCPSocket_lines"
::method available unguarded external "LIBRARY oosockets TCPSocket_available"
::method readable unguarded external "LIBRARY oosockets TCPSocket_readable"
::method description unguarded external "LIBRARY oosockets TCPSocket_description"
::method failure unguarded external "LIBRARY oosockets TCPSocket_failure"
::method state unguarded external "LIBRARY oosockets TCPSocket_state"
::method string unguarded external "LIBRARY oosockets TCPSocket_string"
::method localAddress unguarded external "LIBRARY oosockets TCPSocket_localAddress"
::method localPort unguarded external "LIBRARY oosockets TCPSocket_localPort"
::method remoteAddress unguarded external "LIBRARY oosockets TCPSocket_remoteAddress"
::method remotePort unguarded external "LIBRARY oosockets TCPSocket_remotePort"
::method lineEnd unguarded external "LIBRARY oosockets TCPSocket_lineEnd"
::method "lineEnd=" unguarded external "LIBRARY oosockets TCPSocket_setLineEnd"
::method bufferOutput unguarded external "LIBRARY oosockets TCPSocket_bufferOutput"
::method "bufferOutput=" unguarded external "LIBRARY oosockets TCPSocket_setBufferOutput"
::method handle unguarded external "LIBRARY oosockets TCPSocket_handle"
::method handles unguarded external "LIBRARY oosockets TCPSocket_handles"
::method readTimeout unguarded external "LIBRARY oosockets TCPSocket_readTimeout"
::method "readTimeout=" unguarded external "LIBRARY oosockets TCPSocket_setReadTimeout"
::method writeTimeout unguarded external "LIBRARY oosockets TCPSocket_writeTimeout"
::method "writeTimeout=" unguarded external "LIBRARY oosockets TCPSocket_setWriteTimeout"
::method secure unguarded external "LIBRARY oosockets TCPSocket_secure"
::method protocol unguarded external "LIBRARY oosockets TCPSocket_protocol"
::method cipher unguarded external "LIBRARY oosockets TCPSocket_cipher"
::method applicationProtocol unguarded external "LIBRARY oosockets TCPSocket_applicationProtocol"
::method serverName unguarded external "LIBRARY oosockets TCPSocket_serverName"
::method peerCertificate unguarded external "LIBRARY oosockets TCPSocket_peerCertificate"
::method peerCertificates unguarded external "LIBRARY oosockets TCPSocket_peerCertificates"
::method acceptedIssuers unguarded external "LIBRARY oosockets TCPSocket_acceptedIssuers"
::method startTLS unguarded external "LIBRARY oosockets TCPSocket_startTLS"
::method startTLSServer unguarded external "LIBRARY oosockets TCPSocket_startTLSServer"
::method option unguarded external "LIBRARY oosockets TCPSocket_option"
::method enterRead private unguarded external "LIBRARY oosockets TCPSocket_enterRead"
::method leaveRead private unguarded external "LIBRARY oosockets TCPSocket_leaveRead"
::method options unguarded external "LIBRARY oosockets TCPSocket_options"
::method options class unguarded external "LIBRARY oosockets TCPSocket_classOptions"
::method noDelay unguarded external "LIBRARY oosockets TCPSocket_noDelay"
::method "noDelay=" unguarded external "LIBRARY oosockets TCPSocket_setNoDelay"
::method keepAlive unguarded external "LIBRARY oosockets TCPSocket_keepAlive"
::method "keepAlive=" unguarded external "LIBRARY oosockets TCPSocket_setKeepAlive"
::method keepAliveIdle unguarded external "LIBRARY oosockets TCPSocket_keepAliveIdle"
::method "keepAliveIdle=" unguarded external "LIBRARY oosockets TCPSocket_setKeepAliveIdle"
::method keepAliveInterval unguarded external "LIBRARY oosockets TCPSocket_keepAliveInterval"
::method "keepAliveInterval=" unguarded external "LIBRARY oosockets TCPSocket_setKeepAliveInterval"
::method keepAliveCount unguarded external "LIBRARY oosockets TCPSocket_keepAliveCount"
::method "keepAliveCount=" unguarded external "LIBRARY oosockets TCPSocket_setKeepAliveCount"
::method linger unguarded external "LIBRARY oosockets TCPSocket_linger"
::method "linger=" unguarded external "LIBRARY oosockets TCPSocket_setLinger"
::method receiveBufferSize unguarded external "LIBRARY oosockets TCPSocket_receiveBufferSize"
::method "receiveBufferSize=" unguarded external "LIBRARY oosockets TCPSocket_setReceiveBufferSize"
::method sendBufferSize unguarded external "LIBRARY oosockets TCPSocket_sendBufferSize"
::method "sendBufferSize=" unguarded external "LIBRARY oosockets TCPSocket_setSendBufferSize"


::class TCPServerSocket public

::method init unguarded external "LIBRARY oosockets TCPServerSocket_init"
::method accept unguarded external "LIBRARY oosockets TCPServerSocket_accept"
::method acceptTimeout unguarded external "LIBRARY oosockets TCPServerSocket_acceptTimeout"
::method "acceptTimeout=" unguarded external "LIBRARY oosockets TCPServerSocket_setAcceptTimeout"
::method close unguarded external "LIBRARY oosockets TCPServerSocket_close"
::method handle unguarded external "LIBRARY oosockets TCPServerSocket_handle"
::method handles unguarded external "LIBRARY oosockets TCPServerSocket_handles"
::method localAddress unguarded external "LIBRARY oosockets TCPServerSocket_localAddress"
::method localAddresses unguarded external "LIBRARY oosockets TCPServerSocket_localAddresses"
::method localPort unguarded external "LIBRARY oosockets TCPServerSocket_localPort"
::method string unguarded external "LIBRARY oosockets TCPServerSocket_string"
::method readable unguarded external "LIBRARY oosockets TCPServerSocket_readable"
::method option unguarded external "LIBRARY oosockets TCPServerSocket_option"
::method options unguarded external "LIBRARY oosockets TCPServerSocket_options"
::method options class unguarded external "LIBRARY oosockets TCPServerSocket_classOptions"
::method receiveBufferSize unguarded external "LIBRARY oosockets TCPServerSocket_receiveBufferSize"
::method "receiveBufferSize=" unguarded external "LIBRARY oosockets TCPServerSocket_setReceiveBufferSize"
::method sendBufferSize unguarded external "LIBRARY oosockets TCPServerSocket_sendBufferSize"
::method "sendBufferSize=" unguarded external "LIBRARY oosockets TCPServerSocket_setSendBufferSize"


::class TLSSocket public subclass TCPSocket

::method init unguarded external "LIBRARY oosockets TLSSocket_init"


::class TLSServerSocket public subclass TCPServerSocket

::method init unguarded external "LIBRARY oosockets TLSServerSocket_init"


::class UnixSocket public subclass TCPSocket

::method init unguarded external "LIBRARY oosockets UnixSocket_init"
::method path unguarded external "LIBRARY oosockets UnixSocket_path"
::method options class unguarded external "LIBRARY oosockets UnixSocket_classOptions"


::class UnixServerSocket public subclass TCPServerSocket

::method init unguarded external "LIBRARY oosockets UnixServerSocket_init"
::method path unguarded external "LIBRARY oosockets UnixServerSocket_path"
::method options class unguarded external "LIBRARY oosockets UnixServerSocket_classOptions"


::class UDPSocket public

::method init unguarded external "LIBRARY oosockets UDPSocket_init"
::method send unguarded external "LIBRARY oosockets UDPSocket_send"
::method receive unguarded external "LIBRARY oosockets UDPSocket_receive"
::method peek unguarded external "LIBRARY oosockets UDPSocket_peek"
::method available unguarded external "LIBRARY oosockets UDPSocket_available"
::method readable unguarded external "LIBRARY oosockets UDPSocket_readable"
::method connect unguarded external "LIBRARY oosockets UDPSocket_connect"
::method connected unguarded external "LIBRARY oosockets UDPSocket_connected"
::method disconnect unguarded external "LIBRARY oosockets UDPSocket_disconnect"
::method close unguarded external "LIBRARY oosockets UDPSocket_close"
::method localAddress unguarded external "LIBRARY oosockets UDPSocket_localAddress"
::method localAddresses unguarded external "LIBRARY oosockets UDPSocket_localAddresses"
::method localPort unguarded external "LIBRARY oosockets UDPSocket_localPort"
::method remoteAddress unguarded external "LIBRARY oosockets UDPSocket_remoteAddress"
::method remotePort unguarded external "LIBRARY oosockets UDPSocket_remotePort"
::method string unguarded external "LIBRARY oosockets UDPSocket_string"
::method handle unguarded external "LIBRARY oosockets UDPSocket_handle"
::method handles unguarded external "LIBRARY oosockets UDPSocket_handles"
::method sendTimeout unguarded external "LIBRARY oosockets UDPSocket_sendTimeout"
::method "sendTimeout=" unguarded external "LIBRARY oosockets UDPSocket_setSendTimeout"
::method receiveTimeout unguarded external "LIBRARY oosockets UDPSocket_receiveTimeout"
::method "receiveTimeout=" unguarded external "LIBRARY oosockets UDPSocket_setReceiveTimeout"
::method broadcast unguarded external "LIBRARY oosockets UDPSocket_broadcast"
::method "broadcast=" unguarded external "LIBRARY oosockets UDPSocket_setBroadcast"
::method receiveBufferSize unguarded external "LIBRARY oosockets UDPSocket_receiveBufferSize"
::method "receiveBufferSize=" unguarded external "LIBRARY oosockets UDPSocket_setReceiveBufferSize"
::method sendBufferSize unguarded external "LIBRARY oosockets UDPSocket_sendBufferSize"
::method "sendBufferSize=" unguarded external "LIBRARY oosockets UDPSocket_setSendBufferSize"
::method option unguarded external "LIBRARY oosockets UDPSocket_option"
::method options unguarded external "LIBRARY oosockets UDPSocket_options"
::method options class unguarded external "LIBRARY oosockets UDPSocket_classOptions"


::class MulticastSocket public subclass UDPSocket

::method init unguarded external "LIBRARY oosockets MulticastSocket_init"
::method joinGroup unguarded external "LIBRARY oosockets MulticastSocket_joinGroup"
::method leaveGroup unguarded external "LIBRARY oosockets MulticastSocket_leaveGroup"
::method loopback unguarded external "LIBRARY oosockets MulticastSocket_loopback"
::method "loopback=" unguarded external "LIBRARY oosockets MulticastSocket_setLoopback"
::method networkInterface unguarded external "LIBRARY oosockets MulticastSocket_networkInterface"
::method "networkInterface=" unguarded external "LIBRARY oosockets MulticastSocket_setNetworkInterface"
::method timeToLive unguarded external "LIBRARY oosockets MulticastSocket_timeToLive"
::method "timeToLive=" unguarded external "LIBRARY oosockets MulticastSocket_setTimeToLive"
::method options class unguarded external "LIBRARY oosockets MulticastSocket_classOptions"


::class Datagram public

::method init unguarded
  expose data address port localAddress
  use strict arg data, address, port, localAddress = ""

::method data unguarded
  expose data
  use strict arg
  return data

::method address unguarded
  expose address
  use strict arg
  return address

::method port unguarded
  expose port
  use strict arg
  return port

::method localAddress unguarded
  expose localAddress
  use strict arg
  return localAddress

::method string unguarded
  expose data
  use strict arg
  return data

::method makeString unguarded
  expose data
  use strict arg
  return data


::class DNSRecord public

::method init unguarded
  expose name type ttl data rdata address host preference priority weight port strings text
  use strict arg
  name = .nil; type = .nil; ttl = .nil; data = .nil; rdata = .nil
  address = .nil; host = .nil; preference = .nil; priority = .nil
  weight = .nil; port = .nil; strings = .nil; text = .nil

::attribute name get unguarded
::attribute type get unguarded
::attribute ttl get unguarded
::attribute data get unguarded
::attribute rdata get unguarded
::attribute address get unguarded
::attribute host get unguarded
::attribute preference get unguarded
::attribute priority get unguarded
::attribute weight get unguarded
::attribute port get unguarded
::attribute text get unguarded

::method strings unguarded
  expose strings
  use strict arg
  if strings == .nil then return .nil
  return strings~copy

::method string unguarded
  expose data
  use strict arg
  return data

::method makeString unguarded
  expose data
  use strict arg
  return data


::class NetworkInterface public

::attribute name get
::attribute index get
::attribute addresses get
::attribute up get
::attribute loopback get
::attribute multicast get

::method string
  expose name
  return name


::class TLSOptions public

::method init unguarded external "LIBRARY oosockets TLSOptions_init"
::method trust unguarded external "LIBRARY oosockets TLSOptions_trust"
::method trusted unguarded external "LIBRARY oosockets TLSOptions_trusted"
-- This end's certificates, for the package's own code only.
::method identity package unguarded external "LIBRARY oosockets TLSOptions_identity"
::method certificate unguarded external "LIBRARY oosockets TLSOptions_certificate"
::method clientCertificate unguarded external "LIBRARY oosockets TLSOptions_clientCertificate"
::method "clientCertificate=" unguarded external "LIBRARY oosockets TLSOptions_setClientCertificate"
::method minVersion unguarded external "LIBRARY oosockets TLSOptions_minVersion"
::method "minVersion=" unguarded external "LIBRARY oosockets TLSOptions_setMinVersion"
::method maxVersion unguarded external "LIBRARY oosockets TLSOptions_maxVersion"
::method "maxVersion=" unguarded external "LIBRARY oosockets TLSOptions_setMaxVersion"
::method protocols unguarded external "LIBRARY oosockets TLSOptions_protocols"
::method "protocols=" unguarded external "LIBRARY oosockets TLSOptions_setProtocols"
::method pin unguarded external "LIBRARY oosockets TLSOptions_pin"
::method pins unguarded external "LIBRARY oosockets TLSOptions_pins"
::method revocationList unguarded external "LIBRARY oosockets TLSOptions_revocationList"
::method string unguarded external "LIBRARY oosockets TLSOptions_string"

::method openSSLVersion class unguarded
  use strict arg
  return .nil


::class Certificate public

::method init unguarded external "LIBRARY oosockets Certificate_init"
::method fingerprintOf class unguarded external "LIBRARY oosockets Certificate_fingerprintOf"

::attribute der get unguarded
::attribute fingerprint get unguarded
::attribute subject get unguarded
::attribute issuer get unguarded
::attribute notBefore get unguarded
::attribute notAfter get unguarded
::attribute serial get unguarded

::method names unguarded
  expose names
  use strict arg
  return names~copy

::method pem unguarded
  expose pem
  use strict arg
  return pem

::method string unguarded
  expose subject
  use strict arg
  return subject
