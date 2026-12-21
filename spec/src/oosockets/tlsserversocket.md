---
element: "TLSServerSocket"
kind: class
deviations: [252]
---

# TLSServerSocket

A `TLSServerSocket` of [the ooSockets package](index.md) is a
[`TCPServerSocket`](tcpserversocket.md) whose connections speak TLS: `accept`
returns a [`TLSSocket`](tlssocket.md) whose server's side of the handshake is
made when the socket is first used. The examples present a certificate made
for `localhost` and `127.0.0.1`, which they write to a file first.

r[oosockets.tlsserversocket.new]
`new(port, options [, address] [, backlog])` listens as
[`TCPServerSocket~new`](r:oosockets.tcpserversocket.new) does, with the
[`TLSOptions`](tlsoptions.md) `options`, which are required and checked before
anything listens: options that are not a `TLSOptions` raise `SYNTAX 88.914`,
and [options that cannot make a server](r:oosockets.tlsoptions.server) raise
the error that rule names. `string` returns `a TLSServerSocket on port` and
the port.

```rexx
nl = "0a"x
pem = ,
  "-----BEGIN CERTIFICATE-----"nl ||,
  "MIIBvzCCAWWgAwIBAgIUOzztmY22YwEhADNqILHQYr+KKy4wCgYIKoZIzj0EAwIw"nl ||,
  "FDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MDEwMTAwMDAwMFoYDzIxMjYwMTAx"nl ||,
  "MDAwMDAwWjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO"nl ||,
  "PQMBBwNCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0HlFKze9h4XUXlmM2pKjCHIII"nl ||,
  "HEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LAo4GSMIGPMB0GA1UdDgQWBBRNOy53/BuD"nl ||,
  "Ecog7DFO6RGdkm7FjjAfBgNVHSMEGDAWgBRNOy53/BuDEcog7DFO6RGdkm7FjjAa"nl ||,
  "BgNVHREEEzARgglsb2NhbGhvc3SHBH8AAAEwDAYDVR0TAQH/BAIwADATBgNVHSUE"nl ||,
  "DDAKBggrBgEFBQcDATAOBgNVHQ8BAf8EBAMCB4AwCgYIKoZIzj0EAwIDSAAwRQIh"nl ||,
  "APSzHGqD1LU+EY2/0Dwuk2YmhPoFjA62Uw6upEy8v7FHAiAO23CYtlncXNNbFaZK"nl ||,
  "znMPEv7sH4v1RBtISTcd88AxDw=="nl ||,
  "-----END CERTIFICATE-----"nl ||,
  "-----BEGIN PRIVATE KEY-----"nl ||,
  "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgBCGbCpJPCG6dStjP"nl ||,
  "CbG4+PFJSsDI36ZfKTjpiwYKjSmhRANCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0"nl ||,
  "HlFKze9h4XUXlmM2pKjCHIIIHEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LA"nl ||,
  "-----END PRIVATE KEY-----"nl
call charout "site.pem", pem
call charout "site.pem"
srv = .TLSServerSocket~new(0, .TLSOptions~new~certificate("site.pem"), "127.0.0.1")
say srv~string == "a TLSServerSocket on port" srv~localPort
srv~close
pinned = .TLSOptions~new~certificate("site.pem")~pin(copies("A", 64))
do options over .array~of(.TLSOptions~new, "site.pem", pinned)
  say try(options)
end
junk = .file~new("site.pem")~delete
exit
try: procedure
  use arg options
  signal on syntax
  srv = .TLSServerSocket~new(0, options, "127.0.0.1")
  srv~close
  return "made"
syntax:
  return condition("o")~code
::requires "oosockets.cls"
```

```output
1
88.917
88.914
88.938
```

r[oosockets.tlsserversocket.errors]
Every failure of a `TLSServerSocket` raises `SYNTAX 48.4`; a failure of the
socket underneath, such as a port in use, keeps the system's name for it and
the place `SOCKET` ([the errors rule](r:oosockets.tlssocket.errors)).

```rexx
nl = "0a"x
pem = ,
  "-----BEGIN CERTIFICATE-----"nl ||,
  "MIIBvzCCAWWgAwIBAgIUOzztmY22YwEhADNqILHQYr+KKy4wCgYIKoZIzj0EAwIw"nl ||,
  "FDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MDEwMTAwMDAwMFoYDzIxMjYwMTAx"nl ||,
  "MDAwMDAwWjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO"nl ||,
  "PQMBBwNCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0HlFKze9h4XUXlmM2pKjCHIII"nl ||,
  "HEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LAo4GSMIGPMB0GA1UdDgQWBBRNOy53/BuD"nl ||,
  "Ecog7DFO6RGdkm7FjjAfBgNVHSMEGDAWgBRNOy53/BuDEcog7DFO6RGdkm7FjjAa"nl ||,
  "BgNVHREEEzARgglsb2NhbGhvc3SHBH8AAAEwDAYDVR0TAQH/BAIwADATBgNVHSUE"nl ||,
  "DDAKBggrBgEFBQcDATAOBgNVHQ8BAf8EBAMCB4AwCgYIKoZIzj0EAwIDSAAwRQIh"nl ||,
  "APSzHGqD1LU+EY2/0Dwuk2YmhPoFjA62Uw6upEy8v7FHAiAO23CYtlncXNNbFaZK"nl ||,
  "znMPEv7sH4v1RBtISTcd88AxDw=="nl ||,
  "-----END CERTIFICATE-----"nl ||,
  "-----BEGIN PRIVATE KEY-----"nl ||,
  "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgBCGbCpJPCG6dStjP"nl ||,
  "CbG4+PFJSsDI36ZfKTjpiwYKjSmhRANCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0"nl ||,
  "HlFKze9h4XUXlmM2pKjCHIIIHEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LA"nl ||,
  "-----END PRIVATE KEY-----"nl
call charout "site.pem", pem
call charout "site.pem"
first = .TCPServerSocket~new(0, "127.0.0.1")
signal on syntax
srv = .TLSServerSocket~new(first~localPort, .TLSOptions~new~certificate("site.pem"), "127.0.0.1")
syntax:
c = condition("o")
say c~code c~additional[2] c~additional[5]
first~close
junk = .file~new("site.pem")~delete
::requires "oosockets.cls"
```

```output
48.4 EADDRINUSE SOCKET
```

r[oosockets.tlsserversocket.accept]
`accept` returns a `TLSSocket` as soon as a connection comes, before its
handshake, so that a client that says nothing keeps no other from being
accepted. The handshake is made by the socket's first read or write, within
that call's timeout, or by its first call of `protocol`, `cipher`,
`applicationProtocol`, `serverName`, `peerCertificate`, `peerCertificates` or
`acceptedIssuers`, within `readTimeout`. A handshake that fails makes the read
or write fail as one whose connection failed does: it raises `NOTREADY`, and
`state` is `ERROR` and `description` `ERROR:TLS handshake failed:` with [the
failure's words](r:oosockets.tlssocket.failures). A method that asks what the
handshake agreed on then raises `NOTREADY` and returns what it returns where
no handshake was made. A handshake that runs out of time raises `NOTREADY`
with the description `NOTREADY:TIMEOUT`, and a later call goes on with it.
After a handshake has failed, every later read fails the same way at once
([the deviation rule](r:oosockets.tlsserversocket.deviation.252)).

```rexx
nl = "0a"x
pem = ,
  "-----BEGIN CERTIFICATE-----"nl ||,
  "MIIBvzCCAWWgAwIBAgIUOzztmY22YwEhADNqILHQYr+KKy4wCgYIKoZIzj0EAwIw"nl ||,
  "FDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MDEwMTAwMDAwMFoYDzIxMjYwMTAx"nl ||,
  "MDAwMDAwWjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO"nl ||,
  "PQMBBwNCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0HlFKze9h4XUXlmM2pKjCHIII"nl ||,
  "HEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LAo4GSMIGPMB0GA1UdDgQWBBRNOy53/BuD"nl ||,
  "Ecog7DFO6RGdkm7FjjAfBgNVHSMEGDAWgBRNOy53/BuDEcog7DFO6RGdkm7FjjAa"nl ||,
  "BgNVHREEEzARgglsb2NhbGhvc3SHBH8AAAEwDAYDVR0TAQH/BAIwADATBgNVHSUE"nl ||,
  "DDAKBggrBgEFBQcDATAOBgNVHQ8BAf8EBAMCB4AwCgYIKoZIzj0EAwIDSAAwRQIh"nl ||,
  "APSzHGqD1LU+EY2/0Dwuk2YmhPoFjA62Uw6upEy8v7FHAiAO23CYtlncXNNbFaZK"nl ||,
  "znMPEv7sH4v1RBtISTcd88AxDw=="nl ||,
  "-----END CERTIFICATE-----"nl ||,
  "-----BEGIN PRIVATE KEY-----"nl ||,
  "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgBCGbCpJPCG6dStjP"nl ||,
  "CbG4+PFJSsDI36ZfKTjpiwYKjSmhRANCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0"nl ||,
  "HlFKze9h4XUXlmM2pKjCHIIIHEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LA"nl ||,
  "-----END PRIVATE KEY-----"nl
call charout "site.pem", pem
call charout "site.pem"
srv = .TLSServerSocket~new(0, .TLSOptions~new~certificate("site.pem"), "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say s~class~id s~secure
c~lineOut("GET / HTTP/1.0")
s~readTimeout = 10
signal on notready
say s~lineIn
notready:
say s~state "["s~protocol"]"
s~close; c~close; srv~close
junk = .file~new("site.pem")~delete
::requires "oosockets.cls"
```

```output
TLSSOCKET 1
ERROR []
```

r[oosockets.tlsserversocket.starttlsserver]
`startTLSServer(options)` makes a connected `TCPSocket` or `UnixSocket` TLS's
server and returns the socket, once the handshake is made within
`readTimeout`. `options` are required and refused as `TLSServerSocket~new`
refuses them, before anything changes, so that the connection stays in clear.
TLS cannot start where `startTLS` could not ([the rule](r:oosockets.tlssocket.starttls)),
nor on bytes no `peek` answered ([the rule](r:oosockets.tlssocket.starttls.before)).
A failed handshake, or one a halt ends, closes the socket, and the failure
names the other end's address and port. A server can tell a client that
starts with TLS from one in clear on one port by peeking at the first byte,
which is `"16"x` in TLS's first message.

```rexx
nl = "0a"x
pem = ,
  "-----BEGIN CERTIFICATE-----"nl ||,
  "MIIBvzCCAWWgAwIBAgIUOzztmY22YwEhADNqILHQYr+KKy4wCgYIKoZIzj0EAwIw"nl ||,
  "FDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MDEwMTAwMDAwMFoYDzIxMjYwMTAx"nl ||,
  "MDAwMDAwWjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO"nl ||,
  "PQMBBwNCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0HlFKze9h4XUXlmM2pKjCHIII"nl ||,
  "HEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LAo4GSMIGPMB0GA1UdDgQWBBRNOy53/BuD"nl ||,
  "Ecog7DFO6RGdkm7FjjAfBgNVHSMEGDAWgBRNOy53/BuDEcog7DFO6RGdkm7FjjAa"nl ||,
  "BgNVHREEEzARgglsb2NhbGhvc3SHBH8AAAEwDAYDVR0TAQH/BAIwADATBgNVHSUE"nl ||,
  "DDAKBggrBgEFBQcDATAOBgNVHQ8BAf8EBAMCB4AwCgYIKoZIzj0EAwIDSAAwRQIh"nl ||,
  "APSzHGqD1LU+EY2/0Dwuk2YmhPoFjA62Uw6upEy8v7FHAiAO23CYtlncXNNbFaZK"nl ||,
  "znMPEv7sH4v1RBtISTcd88AxDw=="nl ||,
  "-----END CERTIFICATE-----"nl ||,
  "-----BEGIN PRIVATE KEY-----"nl ||,
  "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgBCGbCpJPCG6dStjP"nl ||,
  "CbG4+PFJSsDI36ZfKTjpiwYKjSmhRANCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0"nl ||,
  "HlFKze9h4XUXlmM2pKjCHIIIHEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LA"nl ||,
  "-----END PRIVATE KEY-----"nl
call charout "site.pem", pem
call charout "site.pem"
srv = .TCPServerSocket~new(0, "127.0.0.1")
options = .TLSOptions~new~certificate("site.pem")
do client over .Client, .Plain
  reply = client~new~start("talk", srv~localPort)
  s = srv~accept
  s~readTimeout = 10
  if s~peek(1) == "16"x then s~startTLSServer(options)
  say s~secure s~lineIn
  s~lineOut("bye")
  s~close
  say reply~result
end
srv~close
junk = .file~new("site.pem")~delete
::requires "oosockets.cls"
::class Client
::method talk
  use arg port
  c = .TLSSocket~new("localhost", port, .TLSOptions~new~trust("site.pem"), 10)
  c~lineOut("over TLS")
  r = c~lineIn
  c~close
  return r
::class Plain
::method talk
  use arg port
  c = .TCPSocket~new("localhost", port, 10)
  c~lineOut("in clear")
  r = c~lineIn
  c~close
  return r
```

```output
1 over TLS
bye
0 in clear
bye
```

## Deviations

r[oosockets.tlsserversocket.deviation.252]
After a handshake of [`accept`'s](r:oosockets.tlsserversocket.accept) has
failed, every later read of the socket fails as the first did, at once: it
raises `NOTREADY`, `state` stays `ERROR` and `description` stays `ERROR:TLS
handshake failed:` with the failure's words, and `chars` answers 0. ooRexx
fails only the first read. A later read waits out `readTimeout` and ends with
`NOTREADY:TIMEOUT`, `chars` answers 1 where the client's bytes were not
taken, and a read ends with `NOTREADY:EOF` only once the client has closed the
connection ([Deviation 252](../deviations.md)).

```rexx
nl = "0a"x
pem = ,
  "-----BEGIN CERTIFICATE-----"nl ||,
  "MIIBvzCCAWWgAwIBAgIUOzztmY22YwEhADNqILHQYr+KKy4wCgYIKoZIzj0EAwIw"nl ||,
  "FDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MDEwMTAwMDAwMFoYDzIxMjYwMTAx"nl ||,
  "MDAwMDAwWjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO"nl ||,
  "PQMBBwNCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0HlFKze9h4XUXlmM2pKjCHIII"nl ||,
  "HEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LAo4GSMIGPMB0GA1UdDgQWBBRNOy53/BuD"nl ||,
  "Ecog7DFO6RGdkm7FjjAfBgNVHSMEGDAWgBRNOy53/BuDEcog7DFO6RGdkm7FjjAa"nl ||,
  "BgNVHREEEzARgglsb2NhbGhvc3SHBH8AAAEwDAYDVR0TAQH/BAIwADATBgNVHSUE"nl ||,
  "DDAKBggrBgEFBQcDATAOBgNVHQ8BAf8EBAMCB4AwCgYIKoZIzj0EAwIDSAAwRQIh"nl ||,
  "APSzHGqD1LU+EY2/0Dwuk2YmhPoFjA62Uw6upEy8v7FHAiAO23CYtlncXNNbFaZK"nl ||,
  "znMPEv7sH4v1RBtISTcd88AxDw=="nl ||,
  "-----END CERTIFICATE-----"nl ||,
  "-----BEGIN PRIVATE KEY-----"nl ||,
  "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgBCGbCpJPCG6dStjP"nl ||,
  "CbG4+PFJSsDI36ZfKTjpiwYKjSmhRANCAAQeq5xWkXk5PICjbZMhsITEzWvKOge0"nl ||,
  "HlFKze9h4XUXlmM2pKjCHIIIHEJmKwd+pbIsX8NNcOQgNSKqOl1Ly1LA"nl ||,
  "-----END PRIVATE KEY-----"nl
call charout "site.pem", pem
call charout "site.pem"
srv = .TLSServerSocket~new(0, .TLSOptions~new~certificate("site.pem"), "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
c~lineOut("GET / HTTP/1.0")
s = srv~accept
s~readTimeout = 1
do i = 1 to 3
  call read s, i
end
say "chars" s~chars
s~close; c~close; srv~close
junk = .file~new("site.pem")~delete
exit
read: procedure
  use arg s, i
  signal on notready
  line = s~lineIn
notready:
  say i s~state s~description~left(26)~strip
  return
::requires "oosockets.cls"
```

```output
1 ERROR ERROR:TLS handshake failed
2 ERROR ERROR:TLS handshake failed
3 ERROR ERROR:TLS handshake failed
chars 0
```
