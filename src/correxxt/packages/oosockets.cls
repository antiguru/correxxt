/* oosockets.cls: TCP and UDP sockets, names, addresses and interfaces, over
   the oosockets library's native methods, written for this interpreter from
   the package's documented behaviour.

   Network's methods are the library's, unguarded, so that a lookup waiting
   in one activity holds up no other activity's call of Network. A
   NetworkInterface is made by Network's interfaces, which sets its object
   variables.

   The socket classes' methods are the library's too, every one unguarded:
   one activity reads a socket while another writes to it or closes it. A
   socket's state is the library's, kept with the object. */

::class Network public

::method resolve class unguarded external "LIBRARY oosockets Network_resolve"
::method canonicalName class unguarded external "LIBRARY oosockets Network_canonicalName"
::method hostName class unguarded external "LIBRARY oosockets Network_hostName"
::method localHostName class unguarded external "LIBRARY oosockets Network_localHostName"
::method localAddresses class unguarded external "LIBRARY oosockets Network_localAddresses"
::method interfaces class unguarded external "LIBRARY oosockets Network_interfaces"
::method lookupTimeout class unguarded external "LIBRARY oosockets Network_lookupTimeout"
::method "lookupTimeout=" class unguarded external "LIBRARY oosockets Network_setLookupTimeout"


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
::method readTimeout unguarded external "LIBRARY oosockets TCPSocket_readTimeout"
::method "readTimeout=" unguarded external "LIBRARY oosockets TCPSocket_setReadTimeout"
::method writeTimeout unguarded external "LIBRARY oosockets TCPSocket_writeTimeout"
::method "writeTimeout=" unguarded external "LIBRARY oosockets TCPSocket_setWriteTimeout"
::method secure unguarded external "LIBRARY oosockets TCPSocket_secure"
::method protocol unguarded external "LIBRARY oosockets TCPSocket_noTlsText"
::method cipher unguarded external "LIBRARY oosockets TCPSocket_noTlsText"
::method applicationProtocol unguarded external "LIBRARY oosockets TCPSocket_noTlsText"
::method serverName unguarded external "LIBRARY oosockets TCPSocket_noTlsText"
::method peerCertificate unguarded external "LIBRARY oosockets TCPSocket_noCertificate"
::method peerCertificates unguarded external "LIBRARY oosockets TCPSocket_noCertificates"
::method acceptedIssuers unguarded external "LIBRARY oosockets TCPSocket_noCertificates"


::class TCPServerSocket public

::method init unguarded external "LIBRARY oosockets TCPServerSocket_init"
::method accept unguarded external "LIBRARY oosockets TCPServerSocket_accept"
::method acceptTimeout unguarded external "LIBRARY oosockets TCPServerSocket_acceptTimeout"
::method "acceptTimeout=" unguarded external "LIBRARY oosockets TCPServerSocket_setAcceptTimeout"
::method close unguarded external "LIBRARY oosockets TCPServerSocket_close"
::method localAddress unguarded external "LIBRARY oosockets TCPServerSocket_localAddress"
::method localAddresses unguarded external "LIBRARY oosockets TCPServerSocket_localAddresses"
::method localPort unguarded external "LIBRARY oosockets TCPServerSocket_localPort"
::method string unguarded external "LIBRARY oosockets TCPServerSocket_string"
::method readable unguarded external "LIBRARY oosockets TCPServerSocket_readable"


::class UnixSocket public subclass TCPSocket

::method init unguarded external "LIBRARY oosockets UnixSocket_init"
::method path unguarded external "LIBRARY oosockets UnixSocket_path"


::class UnixServerSocket public subclass TCPServerSocket

::method init unguarded external "LIBRARY oosockets UnixServerSocket_init"
::method path unguarded external "LIBRARY oosockets UnixServerSocket_path"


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
