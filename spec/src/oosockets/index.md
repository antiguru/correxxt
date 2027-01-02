---
element: "oosockets"
kind: chapter
---

# The ooSockets package

The package `oosockets.cls` gives a program sockets as objects: TCP and UDP
sockets, servers, and the names, addresses and interfaces of the machine. This
page holds what all its classes share: how the package is made available, how
hosts and addresses are written and shown, how a failure is raised, how
certificates are verified, and how a wait for the network is limited and
interrupted. [The Network page](network.md) holds the class that looks up
names and lists the interfaces, and [the DNS page](dns.md) its method that asks
the name servers for records. Every example on these pages works on the
machine itself, without a network.

## Availability

r[oosockets.index.nightly]
Only a nightly build of correxxt ships the package and its native library,
`oosockets`; the stable build, which releases ship, has neither. There
`::requires "oosockets.cls"` loads a file of that name where the search finds
one and otherwise raises 43.901, as for any file that does not exist, and a
native bound from the library `oosockets` raises 98.903, as for any library
that cannot be loaded. The examples on these pages run on a nightly build.

r[oosockets.index.available]
The classes are not preloaded. A program makes them available with
`::requires "oosockets.cls"`, which a nightly build provides; the package's
public classes are then found as any required package's are, and with a
`namespace` on the directive also by that namespace's name. Before that, a name
such as `.Network` is the string it spells.

```rexx
say .Network
call run
exit
run: procedure
  say .network~canonicalName("127.0.0.1")
  say oo:Network~canonicalName("::1")
  return
::requires "oosockets.cls" namespace oo
```

```output
The NETWORK class
127.0.0.1
::1
```

r[oosockets.index.arguments.string]
A host or an address is taken as the argument's string value: an object that
is not a string is sent `STRING`, and what it returns is the host, so that
`.nil` stands for the name `The NIL object`.

```rexx
say .Network~canonicalName(.Home~new)
::class Home
::method string
  return "127.0.0.1"
::requires "oosockets.cls"
```

```output
127.0.0.1
```

## Hosts and addresses

r[oosockets.index.hosts]
A host is a name to be looked up, such as `localhost`, or an address, IPv4 or
IPv6; an IPv6 address is written without brackets. A name may stand for
several addresses, IPv6 and IPv4. An address is never looked up: it is its own
answer at once, whatever the timeout. A host that is the null string raises
`SYNTAX 88.908`. A name not in ASCII must be given in its ASCII form
(`xn--...`); it is not converted.

```rexx
say .Network~resolve("127.0.0.1", 0)~items .Network~resolve("::1", 0)[1]
signal on syntax
say .Network~canonicalName("")
syntax: say condition("o")~code
::requires "oosockets.cls"
```

```output
1 ::1
88.908
```

r[oosockets.index.addresses.forms]
A text is an IPv4 address in every form the system's numbers-and-dots notation
takes: one to four parts separated by dots, each decimal, octal with a leading
`0`, or hexadecimal with a leading `0x` or `0X`, the last part filling the bytes
that remain. It is an IPv6 address in the notation of RFC 4291, with an
optional zone after a `%`. Any other text is a name, among them a text with a
blank before or after it, `[::1]`, and `1.2.3.256`.

```rexx
do host over .array~of("127.1", "0x7f.1", "0177.0.0.1", "2130706433", "10.1.2")
  say host "->" .Network~canonicalName(host, 0)
end
signal on syntax
say .Network~canonicalName("1.2.3.256", 0)
syntax: say condition("o")~additional[2]
::requires "oosockets.cls"
```

```output
127.1 -> 127.0.0.1
0x7f.1 -> 127.0.0.1
0177.0.0.1 -> 127.0.0.1
2130706433 -> 127.0.0.1
10.1.2 -> 10.1.0.2
ETIMEDOUT
```

r[oosockets.index.addresses.shown]
An address the package returns is shown in one form: IPv4 as four decimal
numbers, IPv6 in its short form, in lower case, with the longest run of two
or more zero groups written `::`.

```rexx
say .Network~canonicalName("FE80:0:0:0:0:0:0:A")
say .Network~canonicalName("2001:db8:0:0:1:0:0:1")
::requires "oosockets.cls"
```

```output
fe80::a
2001:db8::1:0:0:1
```

r[oosockets.index.addresses.mapped]
An IPv4-mapped IPv6 address (`::ffff:` and an IPv4 address) is shown as the
IPv4 address it maps.

```rexx
say .Network~canonicalName("::ffff:127.0.0.1") .Network~resolve("::FFFF:7f00:1")[1]
::requires "oosockets.cls"
```

```output
127.0.0.1 127.0.0.1
```

r[oosockets.index.hosts.zones]
The zone of an IPv6 address says which interface it is on. A zone may be the
number of an interface, for any IPv6 address, or the name of one, for a
link-local or an interface-local or link-local multicast address; any other
zone makes the text a name. An address is shown with its zone as the name of
its interface where the zone is the number of one, and as the number where it
is not.

```rexx
say .Network~canonicalName("fe80::1%999999")
::requires "oosockets.cls"
```

```output
fe80::1%999999
```

> Ports, and how a socket's own and its peer's address and port are shown, are
> specified with the socket classes.

## Errors

r[oosockets.index.errors.syntax]
A failure of the network or of the system, such as a host that is not found
or a lookup that runs out of time, raises a `SYNTAX` condition of error 48.
An argument the package does not take raises the condition any method raises
for such an argument (error 88 or 93).

r[oosockets.index.errors.codes]
The code is `48.4` for every failure of the TLS and DTLS classes, a failure of
the socket underneath included, and `48.3` for a failure of any other class.
The message is the code's own text with the first item of `ADDITIONAL` in it;
the code's text is not specified ([the text rule](r:conv.error.text)).

r[oosockets.index.errors.what]
The first item of `ADDITIONAL` is what failed, in plain words, then the hosts
and the port it was for in parentheses, separated by a comma and a blank, the
port after the word `port`: `connection refused (localhost, port 8888)`,
`unknown host (no-such-host.invalid, port 80)`, `timed out (example.org)`,
`name not found (x)`. These words are the same on every system. A failure
that has no words of its own is `system failure`, where the system failed, or
`name lookup failed`, where the resolver did. Where the system's reason says
more than the words do, it follows them after a colon and a blank, and the
words after the colon are not specified.

r[oosockets.index.errors.additional]
The condition's `ADDITIONAL` is an array of six strings: what failed with the
hosts and port in parentheses, as the message has it; the system's name for
the error, such as `ECONNREFUSED` or `EAI_NONAME`, or `ETIMEDOUT` for a timeout
the package's own; the system's number for it, `0` where it has none; the
system's text for it, the null string where it has none; where it failed,
`SOCKET`, `TLS` or `DNS`; and [the kind of the failure](r:oosockets.index.errors.kind).

```rexx
signal on syntax
say .Network~resolve("localhost", 0)
syntax:
c = condition("o")
say c~code
do item over c~additional
  say "["item"]"
end
::requires "oosockets.cls"
```

```output
48.3
[timed out (localhost)]
[ETIMEDOUT]
[0]
[]
[SOCKET]
[TIMEOUT]
```

r[oosockets.index.errors.kind]
The sixth item of `ADDITIONAL` is the kind of the failure, for a program that
does one thing after some failures and another after the rest. It is the same
on every system, whatever the system's name for the error is: `TIMEOUT` for a
timeout, the package's own or the system's; `REFUSED` for a connection to
which nobody listens; `UNREACHABLE` where there is no route to the machine or
to its network; `NAME` for every failure to look a name up, a refused lookup
beyond the [limit](r:oosockets.index.lookups.limit) included, except a
timeout and what the socket of a name server met
([the lookup errors](r:oosockets.dns.lookup.errors)); `CLOSED` for a
use of a socket that is closed, and for a connection that is closed: the
other end's close of it before a TLS handshake was made, its reset of it
(`ECONNRESET`) and a write to one that cannot take output (`EPIPE`);
`CERTIFICATE` where TLS refuses the other
end's certificate, or finds none where one is required, and where the other
end's alert says it refuses this end's
([the failure kinds of TLS](r:oosockets.tlssocket.failures.kind)); `REVOKED`
where the certificate refused is revoked, by this end or by the other; `PERMISSION` where the system does
not allow the call; and `OTHER` for any other failure.

```rexx
t = .TCPServerSocket~new(0, "127.0.0.1")
/* Reserve the TCP port without listening on it. */
s = SockSocket("AF_INET", "SOCK_STREAM", 0)
a.family = "AF_INET"; a.addr = "127.0.0.1"; a.port = 0
if SockBind(s, "a.") \= 0 then exit 1
if SockGetSockName(s, "a.") \= 0 | a.port = 0 then exit 1
port = a.port
u = .UDPSocket~new(0, "127.0.0.1")
u~close
r = .TCPServerSocket~new(0, "127.0.0.1")
w = .TCPSocket~new("127.0.0.1", r~localPort)
v = r~accept
w~shutdownOutput
cases = .array~of(".Network~resolve('kind-timeout.invalid', 0)", -
                  ".Network~resolve('no-such-host.invalid')", -
                  "u~receive", -
                  ".TCPSocket~new('127.0.0.1', port)", -
                  ".TCPServerSocket~new(t~localPort, '127.0.0.1')", -
                  "w~startTLS('localhost')")
do code over cases
  do
    interpret "x =" code
    say "no failure"
  catch c = syntax
    say c~additional[6]
  end
end
t~close; v~close; w~close; r~close
call SockClose s
::requires "oosockets.cls"
::requires "rxsock" library
```

```output
TIMEOUT
NAME
CLOSED
REFUSED
OTHER
CLOSED
```

## Certificates and trust

r[oosockets.index.trust]
A TLS or DTLS client always verifies its server's certificate, and no setting
turns that off. The certificate must be valid at the time of the handshake,
for the host name or the address the client was given, as its subject's
[alternative names](r:oosockets.certificate.names) say (its common name is not
looked at), for a TLS server where its extended key usage names purposes, and
trusted: issued, through the certificates the server sent with it, by a
certificate trusted that may issue others. A server that asks its clients for
a certificate verifies a client's in the same way, without a host name, for a
TLS client, and with [the certificates trusted
explicitly](r:oosockets.tlsoptions.trust) only.

r[oosockets.index.trust.system]
Where the client's [`TLSOptions`](tlsoptions.md) trusts no certificate
explicitly, the system decides whether its server's certificate is trusted,
with the certificates it trusts and by its own rules: on Windows and macOS,
the system's own verification; elsewhere, the certificates of the system's
store. The package itself checks no revocation there, [revocation
lists](r:oosockets.tlsoptions.revocationlist.check) given or not. Where the
system's store holds no certificate, no server's certificate is trusted, and
the handshake fails with the words `certificate is not trusted`. Any other failure of the system
to make its verifier is a failure of the client, reported as a failure of the
system ([the words rule](r:oosockets.index.errors.what)).

r[oosockets.index.trust.explicit]
Where certificates are trusted explicitly
([`TLSOptions~trust`](r:oosockets.tlsoptions.trust)), only those count, on
every system: the system's trusted certificates do not.

r[oosockets.index.trust.issuer]
A certificate trusted explicitly may issue others where its key usage
extension, if it has one, allows signing certificates; its basic constraints
extension, if it has one, says it is a certificate authority; and it has at
least one of these two extensions or is of version 1. Any other certificate
trusted explicitly, such as a server's own that is not an authority, issues no
certificate that is verified: it counts only as the other end's certificate
itself ([the exact rule](r:oosockets.index.trust.exact)).

r[oosockets.index.trust.exact]
A certificate trusted explicitly is also taken as the other end's certificate
itself, even where it could not be verified as issued by one trusted, such as
a certificate that signs itself or that of an authority. It is then checked
for three things only: it must be valid at the time of the handshake; a
server's must be for the host name or the address the client was given, by its
alternative names; and it must be for a TLS server, or for a TLS client, where
its extended key usage names purposes. Nothing else of it is looked at, such as
its key usage, its basic constraints or an extension it marks critical.

r[oosockets.index.trust.words]
A certificate that does not verify fails the handshake, and what failed is one
of these words, the same on every system: `certificate has expired`,
`certificate is not valid yet`, `certificate does not match the host name`,
`certificate is not trusted`, `certificate is not for a TLS server`,
`certificate is not for a TLS client`, `certificate is revoked`, `certificate
is not one of those pinned`, `revocation list is not valid`, and, for a server
that requires a client's certificate, `the client sent no certificate`.

## Lookups

r[oosockets.index.lookups]
A name is looked up by the system's resolver, off the activity that asked: the
activity waits for the answer as for any wait for the network, and the
package's other activities run meanwhile. A lookup whose caller stops waiting,
because its time ran out or a halt came, is given up but not stopped: it ends
on its own.

r[oosockets.index.lookups.join]
The same question asked while a lookup of it is under way waits for that
lookup's answer, and asked within a second of the answer gets that answer at
once, a failure as well. A question is what is asked (the addresses of a name,
its canonical name, the name of an address) and of what. The environment
variable `OOSOCKETS_TEST_LOOKUP_DELAY`, which is for the package's own tests,
holds up each lookup by its milliseconds; a question asked under another value
of it is another question.

r[oosockets.index.test-switches]
The library `oosockets` has a routine `oosockets_test_switches`, which a
program binds with `::ROUTINE ... EXTERNAL "LIBRARY oosockets
oosockets_test_switches"`. It answers 0, which tells the package's tests to
leave out the tests that need one of the switches they set. Of those switches,
correxxt reads only `OOSOCKETS_TEST_LOOKUP_DELAY`
([the join rule](r:oosockets.index.lookups.join)). The routine raises
`SYNTAX 88.922` when it is given an argument.

```rexx
say switches()
signal on syntax
say switches(1)
exit
syntax:
  say condition('O')~code
  exit
::routine switches external "LIBRARY oosockets oosockets_test_switches"
```

```output
0
88.922
```

r[oosockets.index.lookups.limit]
At most 64 lookups are under way at a time, given up or not. A lookup beyond
them is refused at once with `SYNTAX 48.3`, whose `ADDITIONAL` names the
refusal (`too many lookups under way (64)`) and whose error name is
`EAI_AGAIN`, the name of a failure that may succeed later.

## System sockets

r[oosockets.index.handles]
`handle` and `handles` of a `TCPSocket`, a `TCPServerSocket`, a `UDPSocket` and
the classes derived from them answer the sockets of the system that the object
holds, as whole numbers, the descriptors that a program hands to the system.
`handles` returns a new `Array` at every call, with one number for each system
socket: one for a connection, one for each item of `localAddresses` for a server
or a `UDPSocket`, in the order of that array. `handle` returns the first number.
A closed object holds none, so `handle` returns `.nil` and `handles` an empty
array. A number stays the same while its socket is open, and no two open sockets
have the same one; once a socket is closed, the system may give its number to
another. The numbers themselves are the system's choice, and a program should
not rely on any. A method that takes no argument raises `SYNTAX 93.902` when
given one, as [the TCPSocket rule](r:oosockets.tcpsocket.noargs) says.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
a = srv~accept
u = .UDPSocket~new(0, "127.0.0.1")
do s over srv, c, a, u
  say s~class~id s~handle~datatype("W") (s~handles~items) (s~handles[1] == s~handle)
end
say (c~handle \== a~handle) (c~handle \== srv~handle) (a~handle \== srv~handle)
say (srv~handles \== srv~handles)
h = c~handle
c~lineOut("x"); say a~lineIn
say (h == c~handle)
do s over srv, c, a, u
  s~close
  say s~handle s~handles~items
end
::requires "oosockets.cls"
```

```output
TCPSERVERSOCKET 1 1 1
TCPSOCKET 1 1 1
TCPSOCKET 1 1 1
UDPSOCKET 1 1 1
1 1 1
1
x
1
The NIL object 0
The NIL object 0
The NIL object 0
The NIL object 0
```

## Timeouts, activities and HALT

r[oosockets.index.timeouts.argument]
A timeout is `.nil`, for no limit, or a number of seconds that is not
negative; fractions are allowed. A timeout that is omitted is `.nil`. One that
is not a number raises `SYNTAX 88.917`, and a negative one `SYNTAX 88.925`.

```rexx
do t over .array~of("soon", -1, "1e1", 0.5)
  do
    say .Network~resolve("::1", t)[1]
  catch c = syntax
    say c~code
  end
end
::requires "oosockets.cls"
```

```output
88.917
88.925
::1
::1
```

r[oosockets.index.timeouts.limit]
A method's timeout limits all the waiting it does for the network, from the
call on. A timeout of 0 takes only what is at hand: an address, or an answer
the [join rule](r:oosockets.index.lookups.join) gives again.

r[oosockets.index.timeouts.expired]
A method whose timeout runs out raises `SYNTAX 48.3` with `timed out` and the
hosts as what failed, the error name `ETIMEDOUT`, the number `0` and no text;
the methods that the socket pages say return `.nil` or raise `NOTREADY` instead
do so.

```rexx
call value "OOSOCKETS_TEST_LOOKUP_DELAY", 3000, "ENVIRONMENT"
t = time("e")
signal on syntax
say .Network~canonicalName("localhost", 0.2)
syntax:
c = condition("o")
say c~additional[1] c~additional[2] (time("e") - t < 2)
::requires "oosockets.cls"
```

```output no-oracle
timed out (localhost) ETIMEDOUT 1
```

r[oosockets.index.timeouts.activities]
A method that waits for the network makes only the activity that called it
wait; the other activities run on, and may call the package meanwhile.

r[oosockets.index.timeouts.halt]
A halt ends a wait for the network at once, a halt of the activity's message by
`Message~halt` as well as a halt of the program, and the `HALT` condition is
then raised at the call that waited.

r[oosockets.index.timeouts.halt.long]
A halt ends a read or a write of a stream socket that goes on for long without
a wait too, as one does whose peer sends, or takes, the bytes as fast as they
go, and the other activities run while it goes on. How soon the halt is seen
there is not specified. What a read ended so had taken in is kept for the next
read; [the buffer's rule](r:oosockets.tcpsocket.bufferoutput.halt) says what
becomes of a write's bytes.
