---
element: "DNSRecord"
kind: class
deviations: [223, 230, 231, 232, 240]
---

# Network~lookup and DNSRecord

`Network~lookup` of [the ooSockets package](index.md) asks the name servers for
the records of a name of one type, and returns each as a `DNSRecord`. Unlike
the [other lookups](r:oosockets.index.lookups), it does not go through the
system's resolver: the package asks the servers itself, so that a program gets
the same records on every system. The `Network` class's attributes
`nameServers`, `nameServerTimeout` and `nameServerAttempts` say which servers
it asks and how.

The examples ask a name server of their own on the machine: a `UDPSocket`,
`.Dns` below, that answers one question with an answer code and at most one
record, written as the DNS carries it, its name a pointer to the question's
name (`C00C`).

## Asking for records

r[oosockets.dns.lookup]
`lookup(name, type [, timeout])` returns a new `Array` of a `DNSRecord` for
each record of the type asked for in the answer, in the order of the answer,
and an empty one where the name has none of that type. Records of other types
in the answer, such as a `CNAME` before the records of the name it points to,
are not returned. The name and the type are required (`93.901`, `93.903`), and
an argument past the timeout raises `93.902`.

```rexx
s = .Dns~new
s~start("answer", 0, "C00C000F000100000E100009000A046D61696CC00C"x)
r = .Network~lookup("example.test", "MX")
say r~class~id r~items r[1]~class~id
say r[1]~preference r[1]~host
s~start("answer", 0)
say .Network~lookup("example.test", "MX")~items
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
Array 1 DNSRECORD
10 mail.example.test
0
```

r[oosockets.dns.lookup.type]
The type is one of `A`, `AAAA`, `CNAME`, `MX`, `NS`, `PTR`, `SRV` and `TXT`, in
any case, or the number of a type written in digits alone, from 1 to 65535
(`88.907` outside them), for the records of any type. The number of one of the
eight is that type. The numbers 41, 251, 252 and 255 are not types of records
to ask for and raise `88.917`; any other type raises `88.916`.

```rexx
do t over .array~of("SOA", "+5", "", 0, 65536, 41, 255)
  call try t
end
exit
try:
  signal on syntax
  x = .Network~lookup("example.test", arg(1))
syntax: say condition("o")~code
  return
::requires "oosockets.cls"
```

```output
88.916
88.916
88.916
88.907
88.907
88.917
88.917
```

r[oosockets.dns.lookup.name]
The name is taken as it is: no domain is added to it, and no hosts file is read.
A final dot changes nothing, and `.` alone is the root. In a label, `\` and
three decimal digits stand for the byte of that value, and `\` before any other
character for that character (`\.` a dot that is part of the label, `\\` a
backslash); every other byte stands for itself. The null string raises
`88.908`. A name with an empty label, a label longer than 63 bytes, more than
255 bytes as the DNS carries it, a `\` at its end, or a `\` followed by fewer
than three digits ([the deviation rule](r:oosockets.dns.deviation.240)) or by
a value above 255 raises `88.917`.

```rexx
s = .Dns~new
s~start("answer", 0, "C00C0001000100000E100004C0000201"x)
r = .Network~lookup("a\.b.ex\097mple.test.", "A")
say r[1]~name r[1]~address
do n over .array~of("", "a..b", "a\", "a\999.b")
  call try n
end
exit
try:
  signal on syntax
  x = .Network~lookup(arg(1), "A")
syntax: say condition("o")~code
  return
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
a\.b.example.test 192.0.2.1
88.908
88.917
88.917
88.917
```

r[oosockets.dns.lookup.ptr]
For `PTR`, by its name or its number, a name that is an IPv4 address in dotted
decimal or an IPv6 address, with or without a zone, is asked as its reverse
name: its bytes backwards under `in-addr.arpa`, its hexadecimal digits
backwards under `ip6.arpa`. The other forms of an IPv4 address are names.

```rexx
s = .Dns~new
s~start("answer", 0, "C00C000C000100000E10000604686F737400"x)
r = .Network~lookup("192.0.2.1", "PTR")
say r[1]~name r[1]~host
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
1.2.0.192.in-addr.arpa host
```

r[oosockets.dns.lookup.asking]
The servers are asked one after the other, in their order, in rounds: each
round asks each server once and waits for its answer `nameServerTimeout`
seconds, and `nameServerAttempts` rounds are made. The question asks for
recursion and goes over UDP, with EDNS saying that an answer of up to 1232
bytes is taken. A server that answers it with `FORMERR` is asked again without
EDNS, and for the rest of the lookup without it; an answer that says it did
not fit is asked for again over TCP. A datagram that is not the answer to the
question (another id, or another question) is dropped, and the answer is
waited for still; so is a message that does not say it is an answer to a
`QUERY`. A server that answers with an error other than `NXDOMAIN`, whose
answer cannot be read, whose socket fails, or that does not answer in time, is
left for the next one.

```rexx
first = .Dns~new
second = .Dns~new
.Network~nameServers = .array~of("127.0.0.1" first~port, "127.0.0.1" second~port)
first~start("answer", 2)
second~start("answer", 0, "C00C0001000100000E100004C0000201"x)
say .Network~lookup("example.test", "A")[1]~address
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
::method port
  expose u
  return u~localPort
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
192.0.2.1
```

r[oosockets.dns.lookup.errors]
A lookup that gets no records raises `SYNTAX 48.3`. A name that does not exist
(`NXDOMAIN`) ends the lookup at once: `name not found`, then the name as it was
given. Otherwise, when no server has answered, the error of the last one asked
is raised: what it answered, about the name (`the name server failed` for
`SERVFAIL`, `the name server refused the question` for `REFUSED`, `the name
server's answer could not be read` for an answer that cannot be read); what its
socket met, about the server's address and port; or a timeout, about the name.
For an answer of a server, the second item of `ADDITIONAL` is the name of the
answer code (`NXDOMAIN`, `SERVFAIL`, `REFUSED`, `FORMERR`, `NOTIMP`, the names
the DNS gives the others, or `RCODE` and the number for one it gives no name:
[the deviation rule](r:oosockets.dns.deviation.230)), or `BADANSWER` for an
answer that cannot be read; the third its number (0 for
`BADANSWER`), the fourth the null string, the fifth `DNS` and the sixth `NAME`
([the kind rule](r:oosockets.index.errors.kind)). What a server's socket met
has the kind that rule gives that failure. A connection over
TCP that the server ends before its answer is whole, before any of it or inside
it, is not an answer of the server but what its socket met: `ECONNRESET`, about
the server's address and port, its fifth item `SOCKET`. A message of no bytes
is an answer that cannot be read. Bytes after the length the answer says are
ignored.

```rexx
s = .Dns~new
s~start("answer", 3)
signal on syntax
x = .Network~lookup("nothing.example.test", "A")
syntax:
  a = condition("o")~additional
  say condition("o")~code
  say a[1]
  say a[2] a[3] "["a[4]"]" a[5] a[6]
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
48.3
name not found (nothing.example.test)
NXDOMAIN 3 [] DNS NAME
```

r[oosockets.dns.lookup.timeout]
The timeout limits the whole lookup, every server and round, as [the timeout
rule](r:oosockets.index.timeouts.argument) takes it; without one,
[`lookupTimeout`](r:oosockets.network.lookuptimeout.limits) does, and without
that the servers' waits and rounds alone. When it runs out, `48.3` is raised,
`timed out` about the name, its error name `ETIMEDOUT`, its place `SOCKET`
([the deviation rule](r:oosockets.dns.deviation.231)) and its kind `TIMEOUT`.
A `HALT` ends the lookup's wait, and is raised at the line that called it.

```rexx
u = .UDPSocket~new(0, "127.0.0.1")           -- a server that does not answer
.Network~nameServers = .array~of("127.0.0.1" u~localPort)
signal on syntax
t = time("e")
x = .Network~lookup("example.test", "A", 0.2)
syntax:
  a = condition("o")~additional
  say a[1] a[2] a[6] (time("e") - t < 2)
::requires "oosockets.cls"
```

```output
timed out (example.test) ETIMEDOUT TIMEOUT 1
```

## The name servers

r[oosockets.dns.servers]
The servers a lookup asks, the seconds it waits for each and the rounds it
makes are those set with `nameServers`, `nameServerTimeout` and
`nameServerAttempts`; each that is not set is the system's, or, where the
variable of the package's own tests is set, that variable's.

r[oosockets.dns.servers.system]
On Unix, the system's servers are those of the `nameserver` lines of
`/etc/resolv.conf`, in order, each an IPv4 address in dotted decimal or an IPv6
address; this machine (`127.0.0.1`) where it has none. Its `timeout:` option
says the seconds, from 1 to 30, and its `attempts:` option the rounds, from 1 to
5; without them, 5 seconds and 2 rounds. On Windows, they are the name
servers of the network interfaces that are up, interface by interface in the
order the system lists them, as the book's description of `lookup` has it,
but for the site-local addresses (`fec0::/10`), which a system lists in the
place of servers an interface does not have, and with a link-local address
(`fe80::/10`) reached through the interface that lists it; this machine
(`127.0.0.1`) where none of them has any; and 5 seconds and 2 rounds. They are
read anew for each lookup begun and each reading of the attributes.

r[oosockets.dns.nameservers.get]
`nameServers` returns a new `Array` of the servers, each a string: its address
as [the addresses rule](r:oosockets.index.addresses.shown) shows it, and,
where its port is not 53, a blank and the port.

r[oosockets.dns.nameservers.set]
`nameServers=` sets them, for every lookup the interpreter begins from then on,
in every activity, to the items of an `Array` or any other collection, at least
one; each is an address, an IPv4 address in dotted decimal or an IPv6 address,
and maybe after blanks a port from 1 to 65535 in digits. `.nil` sets them back
to the system's. Anything else raises `88.917`, and the servers stay as they
were.

```rexx
n = .Network
n~nameServers = .list~of("192.0.2.1 53", "2001:db8::1  05353")
say n~nameServers~toString(, ",")
do bad over .array~of("192.0.2.1", .array~new, .array~of("ns.example.test"), .array~of("192.0.2"))
  call try "nameServers", bad
end
say n~nameServers~toString(, ",")
exit
try:
  signal on syntax
  n~send(arg(1)"=", arg(2))
  return
syntax: say condition("o")~code
  return
::requires "oosockets.cls"
```

```output
192.0.2.1,2001:db8::1 5353
88.917
88.917
88.917
88.917
192.0.2.1,2001:db8::1 5353
```

r[oosockets.dns.nameservertimeout]
`nameServerTimeout` returns the seconds a lookup waits for each server, as they
were set, or the system's.

r[oosockets.dns.nameservertimeout.set]
`nameServerTimeout=` sets them, for every lookup begun from then on, to a
number of seconds above 0, fractions allowed, or to `.nil`, the system's again.
A number above 0 that is smaller than a nanosecond is a nanosecond.
0, a negative number and anything that is not a number raise `88.917`.

r[oosockets.dns.nameserverattempts]
`nameServerAttempts` returns the rounds a lookup makes, a whole number, as set,
or the system's.

r[oosockets.dns.nameserverattempts.set]
`nameServerAttempts=` sets them, for every lookup begun from then on, to a whole
number from 1 to 100, or to `.nil`, the system's again. A value that is not a
whole number raises `88.905`, a whole number outside them `88.907`.

```rexx
n = .Network
n~nameServerTimeout = "0.50"
n~nameServerAttempts = "05"
say n~nameServerTimeout n~nameServerAttempts
do bad over .array~of(0, -1, "x")
  call try "nameServerTimeout", bad
end
do bad over .array~of(1.5, 0, 101)
  call try "nameServerAttempts", bad
end
exit
try:
  signal on syntax
  n~send(arg(1)"=", arg(2))
  return
syntax: say condition("o")~code
  return
::requires "oosockets.cls"
```

```output
0.50 5
88.917
88.917
88.917
88.905
88.907
88.907
```

## DNSRecord

r[oosockets.dns.record]
A `DNSRecord` has the record's `name`, `type`, `ttl` (its time to live, in
seconds), `data` and `rdata`, and the values of its type: `address` of an `A`
or `AAAA` record; `host` of a `CNAME`, `NS` or `PTR` record, the mail server of
an `MX` record and the target of an `SRV` record; `preference` of an `MX`
record; `priority`, `weight` and `port` of an `SRV` record; `strings`, an
`Array` of the strings of a `TXT` record, and `text`, those strings joined.
An attribute that is not of the record's type is `.nil`. `string` and
`makeString` return `data`. The attributes cannot be set, and none of these
methods takes an argument (`93.902`). A `DNSRecord` is made by `lookup`; what
`DNSRecord~new` returns is unspecified.

```rexx
s = .Dns~new
s~start("answer", 0, "C00C0021000100000E10000C000A000513C403736970C00C"x)
r = .Network~lookup("_sip._tcp.example.test", "SRV")[1]
say r~name r~type r~ttl
say r~priority r~weight r~port r~host
say r (r~address == .nil) (r~preference == .nil) (r~text == .nil)
s~start("answer", 0, "C00C0010000100000E10000703616263016400"x)
r = .Network~lookup("example.test", "TXT")[1]
say r~strings~items r~text r~data
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
_sip._tcp.example.test SRV 3600
10 5 5060 sip._sip._tcp.example.test
10 5 5060 sip._sip._tcp.example.test 1 1 1
3 abcd "abc" "d" ""
```

r[oosockets.dns.record.names]
A name, a record's `name` and `host`, is written as zone files write it: its
labels joined by dots, without the final dot, and `.` for the root; in a label,
`\.` for a dot, `\\` for a backslash, and `\` and three decimal digits for a
byte that is not a visible ASCII character (a blank is `\032`), but for the
labels of a service instance ([the instance
rule](r:oosockets.dns.record.names.instance)). The `name` is that of the
record, which is the name asked for, or, where that name is an alias, the name
the answer gives the record.

r[oosockets.dns.record.names.instance]
The labels of a name that come before a service and its protocol, a label of an
underscore and at least one more byte followed by `_tcp` or `_udp` in any case
(DNS service discovery, RFC 6763), are the name of an instance of the service,
which is text in UTF-8, and are written as that text: in them `\.` is a dot,
`\\` a backslash, and `\` and three decimal digits stand only for a byte that
is not part of UTF-8 and for each byte of a character that is not seen: one of
Unicode's general categories `Cc`, `Cf`, `Zl` and `Zp`, or of the blocks
U+2060 to U+206F and U+E0000 to U+E007F. Where a name has several such pairs,
every label before the last of them is so written. The service's label, the
protocol's and the labels after them are written as any other.

```rexx
s = .Dns~new
tail = "04"x"_ipp" || "04"x"_tcp" || "07"x"example" || "04"x"test" || "00"x
do instance over .array~of("B" || "C3BC"x || "ro Drucker", "a" || "E2808B"x || "b", "a" || "FC"x)
  rdata = instance~length~d2c || instance || tail
  s~start("answer", 0, "C00C000C000100000E10"x || rdata~length~d2c(2) || rdata)
  say .Network~lookup("_ipp._tcp.example.test", "PTR")[1]~host
end
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
Büro Drucker._ipp._tcp.example.test
a\226\128\139b._ipp._tcp.example.test
a\252._ipp._tcp.example.test
```

r[oosockets.dns.record.type]
`type` is the type's name for one of the eight types, in upper case, and
`TYPE` followed by its number for any other.

r[oosockets.dns.record.data]
`data` is the record's data as zone files write it: an `A` record's address, an
`AAAA` record's as RFC 5952 writes it, an IPv4-mapped one with its last 32
bits in dotted decimal ([the deviation rule](r:oosockets.dns.deviation.232)),
every other one, the deprecated IPv4-compatible range (`::a.b.c.d`) included,
in hexadecimal (`::1:2`); the `host` of a `CNAME`, `NS` or `PTR`
record; the preference and the host of an `MX` record, and the priority, the
weight, the port and the target of an `SRV` record, separated by blanks; the
strings of a `TXT` record, each in double quotes with `\` before a double quote
or a backslash in it, separated by blanks. For any other type, it is RFC 3597's
form: `\#`, a blank, the number of bytes, and, where there are any, a blank and
the bytes in upper-case hexadecimal.

r[oosockets.dns.record.rdata]
`rdata` is the record's data as bytes. A name in the data of one of the eight
types is written out in full, label by label, however the server compressed it,
so that the bytes are the record's own whichever server sent them. So is each
name in the data of the other types that RFC 3597's section 4 names as holding
names a server may compress: `MD`, `MF`, `SOA`, `MB`, `MG`, `MR` and `MINFO`
(3, 4, 6, 7, 8, 9 and 14), and `RP`, `AFSDB`, `RT`, `SIG`, `PX`, `NXT` and
`NAPTR` (17, 18, 21, 24, 26, 30 and 35), whose `data` is the generic form of
those bytes ([the SOA rule](r:oosockets.dns.record.rdata.names)). In those,
the bytes after the last name are kept as the server sent them, however many
they are. Data of one of those types that ends before its last name does,
because a name or a field before it is cut short, makes the answer one that
cannot be read, as data of one of the eight types that is not its type's does.

```rexx
s = .Dns~new
s~start("answer", 0, "C00C000F000100000E100009000A046D61696CC00C"x)
r = .Network~lookup("example.test", 15)[1]
say r~type r~data
say r~rdata~c2x
s~start("answer", 0, "C00C0101000100000E1000050005697373"x)
r = .Network~lookup("example.test", 257)[1]
say r~type r~data (r~rdata == "0005697373"x)
s~start("answer", 0, "C00C0011000100000E100006016DC00CC00C"x)
r = .Network~lookup("example.test", 17)[1]
say r~type r~data
s~start("answer", 0, "C00C0006000100000E1000020102"x)
.Network~nameServerAttempts = 1
signal on syntax
r = .Network~lookup("example.test", 6)[1]
syntax:
c = condition("o")
say c~code c~additional[2] c~additional[6]
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
MX 10 mail.example.test
000A046D61696C076578616D706C65047465737400
TYPE257 \# 5 0005697373 1
TYPE17 \# 30 016D076578616D706C65047465737400076578616D706C65047465737400
48.3 BADANSWER NAME
```

r[oosockets.dns.record.rdata.names]
The names in the data of an `SOA`, `MB`, `MG`, `MR` or `MINFO` record, and of
the other types RFC 1035 defines with names, where the data can be read as the
type's, are written out in full in its `rdata` and `data`, as RFC 3597's
section 4 says a reader of those types must take them, not left as the
pointers the server compressed them with.

```rexx
s = .Dns~new
s~start("answer", 0, "C00C0006000100000E100018C00CC00C0000000100000002000000030000000400000005"x)
say .Network~lookup("example.test", 6)[1]~data
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
\# 48 076578616D706C65047465737400076578616D706C650474657374000000000100000002000000030000000400000005
```

## Deviations

r[oosockets.dns.deviation.223]
A method of the package that takes no arguments raises `SYNTAX 93.902` when
given one, as [the TCPSocket rule](r:oosockets.tcpsocket.deviation.223) has
it. ooRexx ignores the argument for a `DNSRecord`'s `string` and
`makeString`, so that the example below prints `192.0.2.1` there
(Deviation 223).

```rexx
s = .Dns~new
s~start("answer", 0, "C00C0001000100000E100004C0000201"x)
r = .Network~lookup("example.test", "A")[1]
signal on syntax
say r~string(1)
syntax: say condition("o")~code
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
93.902
```

r[oosockets.dns.deviation.230]
The answer codes 6 to 11 are named in the second item of `ADDITIONAL` as the
DNS names them, `YXDOMAIN`, `YXRRSET`, `NXRRSET`, `NOTAUTH`, `NOTZONE` and
`DSOTYPENI`, and the codes 12 to 15, which have no name, `RCODE` and the
number. ooRexx names 6 to 11 `RCODE` and the number as well, so that the
example below prints `RCODE 6` there (Deviation 230).

```rexx
s = .Dns~new
.Network~nameServerAttempts = 1
s~start("answer", 6)
signal on syntax
x = .Network~lookup("example.test", "A")
syntax: say condition("o")~additional[2]
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
YXDOMAIN
```

r[oosockets.dns.deviation.231]
A lookup that runs out of time names `SOCKET` as the place of the error, the
fifth item of `ADDITIONAL`, as every other wait of the package that runs out
does: no name server said anything. ooRexx names `DNS` there, so that the
example below prints `DNS` (Deviation 231).

```rexx
u = .UDPSocket~new(0, "127.0.0.1")           -- a server that does not answer
.Network~nameServers = .array~of("127.0.0.1" u~localPort)
signal on syntax
x = .Network~lookup("example.test", "A", 0.2)
syntax: say condition("o")~additional[5]
::requires "oosockets.cls"
```

```output
SOCKET
```

r[oosockets.dns.deviation.232]
The address of an `AAAA` record that is an IPv4-mapped address is written
with its last 32 bits in dotted decimal, as RFC 5952's section 5 says it is
best written.
ooRexx writes those bits as two hexadecimal groups, so that the example below
prints `::ffff:102:304` there (Deviation 232).

```rexx
s = .Dns~new
s~start("answer", 0, "C00C001C000100000E10001000000000000000000000FFFF01020304"x)
say .Network~lookup("example.test", "AAAA")[1]~address
::requires "oosockets.cls"
::class Dns
::method init
  expose u
  u = .UDPSocket~new(0, "127.0.0.1")
  .Network~nameServers = .array~of("127.0.0.1" u~localPort)
::method answer unguarded
  expose u
  use arg code, record = ""
  d = u~receive
  q = d~data
  pos = 13
  do while q~subchar(pos) \== "00"x
    pos += q~subchar(pos)~c2d + 1
  end
  head = q~left(2) || "81"x || (128 + code)~d2c || "0001"x
  head ||= (record \== "")~d2c(2) || "00000000"x
  u~send(head || q~substr(13, pos - 8) || record, d~address, d~port)
```

```output
::ffff:1.2.3.4
```

r[oosockets.dns.deviation.240]
A `\` followed by one or two digits, and not a third, in a name given to
`lookup` is not a name: `SYNTAX 88.917` is raised before any server is asked,
as for any other escape that is not one. ooRexx takes such a name and asks
for it, so that the example below raises `48.3` there, about the closed port
it asks (Deviation 240).

```rexx
u = .UDPSocket~new(0, "127.0.0.1")       -- a port where no server listens
.Network~nameServers = .array~of("127.0.0.1" u~localPort)
.Network~nameServerAttempts = 1
u~close
signal on syntax
x = .Network~lookup("a\12.example", "A")
syntax: say condition("o")~code
::requires "oosockets.cls"
```

```output
88.917
```

