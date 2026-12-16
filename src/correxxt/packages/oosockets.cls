/* oosockets.cls: TCP and UDP sockets, names, addresses and interfaces, over
   the oosockets library's native methods, written for this interpreter from
   the package's documented behaviour.

   Network's methods are the library's, unguarded, so that a lookup waiting
   in one activity holds up no other activity's call of Network. A
   NetworkInterface is made by Network's interfaces, which sets its object
   variables. */

::class Network public

::method resolve class unguarded external "LIBRARY oosockets Network_resolve"
::method canonicalName class unguarded external "LIBRARY oosockets Network_canonicalName"
::method hostName class unguarded external "LIBRARY oosockets Network_hostName"
::method localHostName class unguarded external "LIBRARY oosockets Network_localHostName"
::method localAddresses class unguarded external "LIBRARY oosockets Network_localAddresses"
::method interfaces class unguarded external "LIBRARY oosockets Network_interfaces"
::method lookupTimeout class unguarded external "LIBRARY oosockets Network_lookupTimeout"
::method "lookupTimeout=" class unguarded external "LIBRARY oosockets Network_setLookupTimeout"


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
