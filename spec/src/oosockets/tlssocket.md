---
element: "TLSSocket"
kind: class
deviations: [251, 253]
---

# TLSSocket

A `TLSSocket` of [the ooSockets package](index.md) is a
[`TCPSocket`](tcpsocket.md) whose bytes go through TLS: it reads, writes,
waits and closes as a `TCPSocket` does, and its TLS methods answer what the
handshake agreed on. A plain `TCPSocket` or `UnixSocket` becomes the same with
`startTLS` or `startTLSServer`. The examples trust a server's certificate made
for `localhost` and `127.0.0.1`, which they write to a file first.

r[oosockets.tlssocket.new]
`new(host, port [, options] [, connectTimeout] [, localAddress] [, localPort])`
connects as [`TCPSocket~new`](r:oosockets.tcpsocket.new) does and then makes
the TLS handshake as the client, within what is left of `connectTimeout`, or
without a limit where it is omitted. `options` is a
[`TLSOptions`](tlsoptions.md), and where it is omitted or `.nil` the defaults
of `TLSOptions~new` are used, so that the system decides whether the server's
certificate is trusted. Options that are not a `TLSOptions` raise
`SYNTAX 88.914`, a host that is a collection raises `SYNTAX 88.938`, and one
that is [no name at all](r:oosockets.tlssocket.name.refused) `88.908` or
`88.917`, all before anything is looked up: the certificate is verified for one
host, and a list of hosts to try is a `TCPSocket`'s, which `startTLS` with the
name the certificate has secures. Where the handshake fails, the socket is closed and
`new` raises [the errors](r:oosockets.tlssocket.errors). A halt during the
handshake closes the socket too. When a change to the system's trusted
certificates made while the program runs is seen by a later handshake is not
specified.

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
srv = .TLSServerSocket~new(0, .TLSOptions~new~~certificate("site.pem"), "127.0.0.1")
say srv~string~word(2)
reply = .Server~new~start("echo", srv)
options = .TLSOptions~new~~trust("site.pem")
c = .TLSSocket~new("localhost", srv~localPort, options, 10)
say c~secure c~protocol c~serverName
say c~peerCertificate~subject (c~peerCertificate == c~peerCertificate)
c~lineOut("hello")
say c~lineIn
c~close
say reply~result
srv~close
junk = .file~new("site.pem")~delete
::requires "oosockets.cls"
::class Server
::method echo
  use arg srv
  s = srv~accept
  s~readTimeout = 10
  line = s~lineIn
  s~lineOut(line)
  answer = s~class~id s~secure s~protocol s~serverName s~applicationProtocol"."
  s~close
  return answer
```

```output
TLSServerSocket
1 TLSv1.3 localhost
CN=localhost 1
hello
TLSSOCKET 1 TLSv1.3 localhost .
```

r[oosockets.tlssocket.name]
A client asks for the host it was given, without a dot at its end, and
verifies the server's certificate for it ([the trust
rules](r:oosockets.index.trust)): a host name is sent to the server as the
name the client asks for, and an address is verified as an address and sends
no name.

r[oosockets.tlssocket.name.refused]
The null string is no name to verify a certificate for, and raises `SYNTAX
88.908`; a name with a NUL (`'00'x`) anywhere in it raises `SYNTAX 88.917`.
`TLSSocket~new` raises them before it looks anything up, and `startTLS` before
it does anything to the connection, which stays open, without TLS, and can be
used. A socket whose own host is the null string must therefore be given a
name. An object that is no string is the name it answers `STRING` with, as
[any host](r:oosockets.index.arguments.string) is.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
do name over "", "localhost" || "00"x, .Unnamed~new
  call try c, "startTLS", name
  call try .TLSSocket, "new", name, srv~localPort
end
c~lineOut("still in clear")
say s~lineIn c~secure
c~close
s~close
srv~close
exit
try: procedure
  use arg receiver, method, name, port
  signal on syntax
  if method == "new" then receiver~new(name, port)
  else receiver~startTLS(name)
  say "taken"
  return
syntax:
  say method condition("o")~code
  return
::class Unnamed
::method string
  return ""
::requires "oosockets.cls"
```

```output
startTLS 88.908
new 88.908
startTLS 88.917
new 88.917
startTLS 88.908
new 88.908
still in clear 0
```

r[oosockets.tlssocket.errors]
Every failure of a `TLSSocket`, of `startTLS` and `startTLSServer`, and of a
socket's options once TLS has started on it raises `SYNTAX 48.4`
([the codes](r:oosockets.index.errors.codes)). A failure of the socket
underneath, such as a connection refused, a host not found or a socket closed,
keeps the system's name and number for it and the place `SOCKET`. A handshake
that runs out of time is `timed out` with the name `ETIMEDOUT` and the place
`TLS`, and a failure of the handshake itself has the place `TLS`
([the failure rule](r:oosockets.tlssocket.failures)).

```rexx
/* Reserve the TCP port without listening on it. */
held = SockSocket("AF_INET", "SOCK_STREAM", 0)
a.family = "AF_INET"; a.addr = "127.0.0.1"; a.port = 0
if SockBind(held, "a.") \= 0 then exit 1
if SockGetSockName(held, "a.") \= 0 | a.port = 0 then exit 1
port = a.port
signal on syntax
s = .TLSSocket~new("127.0.0.1", port, , 5)
syntax:
c = condition("o")
say c~code c~additional[2] c~additional[5]
parse value c~additional[1] with what " ("
say what
call SockClose held
::requires "rxsock" library
::requires "oosockets.cls"
```

```output
48.4 ECONNREFUSED SOCKET
connection refused
```

r[oosockets.tlssocket.failures]
What a failed handshake says, as the first item of `ADDITIONAL`, is the same
on every system. A certificate that does not verify says [the certificate's
words](r:oosockets.index.trust.words) alone. The other end's close of the
connection before the handshake was made says `the peer closed the connection
during the handshake`, with the name `EOF` and the number `0`. Its reset of the
connection says `connection reset by peer`, with the name `ECONNRESET`, the
system's number and the place `SOCKET`, as for any [system
failure](r:oosockets.index.errors.additional). Any other
failure says `handshake failed:` and words for what failed: `no application
protocol in common`, `alert from the peer:` with the alert's name in words
([the alerts rule](r:oosockets.tlssocket.failures.alerts)), `the peer does not
speak TLS`, `the peer broke the protocol`, `no version or cipher in common`,
or `the protocol failed`, with the name `TLS` and the number `0` but for an
alert. The fourth item's text, and words after a colon that follow those
([the words rule](r:oosockets.index.errors.what)), are not specified. A socket
whose handshake failed shows `ERROR:TLS handshake failed:` and the same words
in its `description`.

r[oosockets.tlssocket.failures.names]
The name and number of a certificate that does not verify are
`X509_V_ERR_CERT_HAS_EXPIRED` and `10` for `certificate has expired`,
`X509_V_ERR_CERT_NOT_YET_VALID` and `9` for `certificate is not valid yet`,
`X509_V_ERR_HOSTNAME_MISMATCH` and `62` for `certificate does not match the
host name`, `X509_V_ERR_INVALID_PURPOSE` and `26` for one not for a TLS
server or client, `X509_V_ERR_CERT_REVOKED` and `23` for `certificate is
revoked`, and `X509_V_ERR_APPLICATION_VERIFICATION` and `50` for `certificate
is not one of those pinned`. A certificate that is not trusted has
`X509_V_ERR_DEPTH_ZERO_SELF_SIGNED_CERT` and `18` where it signs itself, and
`X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT_LOCALLY` and `20` otherwise. A server
that requires a client's certificate and is sent none has
`TLS_NO_PEER_CERTIFICATE` and `199`. Any other has `TLS` and `0`.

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
reply = .Server~new~start("serve", srv)
s = .TCPSocket~new("127.0.0.1", srv~localPort)
s~readTimeout = 10
signal on syntax
s~startTLS("other.example", .TLSOptions~new~~trust("site.pem"))
syntax:
c = condition("o")
parse value c~additional[1] with what " ("
parse var what what ":"
say c~code "["what"]" c~additional[2] c~additional[3] c~additional[5]
say s~description
say reply~result~left(17)
srv~close
junk = .file~new("site.pem")~delete
exit
::requires "oosockets.cls"
::class Server
::method serve
  use arg srv
  s = srv~accept
  s~readTimeout = 10
  signal on syntax
  s~startTLSServer(.TLSOptions~new~~certificate("site.pem"))
  return "made"
syntax:
  s~close
  return condition("o")~additional[1]
```

```output
48.4 [certificate does not match the host name] X509_V_ERR_HOSTNAME_MISMATCH 62 TLS
UNKNOWN:
handshake failed:
```

r[oosockets.tlssocket.failures.kind]
The kind of a failed handshake, the sixth item of `ADDITIONAL` ([the
kinds](r:oosockets.index.errors.kind)), is `CERTIFICATE` for a certificate
that does not verify and for a client that sent none where the server
requires one, but `REVOKED` for `certificate is revoked`. An alert from the
other end has the kind [the alerts rule](r:oosockets.tlssocket.failures.alerts)
gives it. It is `CLOSED` for the other end's close or reset during the
handshake, `TIMEOUT` for a handshake that runs out of time, and `OTHER` for any
other failure. A refusal of the
package's own, such as `data arrived before the TLS handshake` or a file that
`TLSOptions` cannot use, is `OTHER` too.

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
reply = .Server~new~start("serve", srv)
do how over "a certificate", "a close", "a close unread", "a reset"
  do
    s = .TLSSocket~new("localhost", srv~localPort, , 10)
  catch c = syntax
    parse value c~additional[1] with what " ("
    parse var what what ":"
    say how":" c~additional[6] "["what"]"
  end
end
srv~close
junk = .file~new("site.pem")~delete
exit
::requires "oosockets.cls"
::class Server
::method serve
  use arg srv
  s = srv~accept
  do
    s~startTLSServer(.TLSOptions~new~~certificate("site.pem"))
  catch syntax
  end
  s~close
  s = srv~accept
  s~readTimeout = 10
  s~read
  s~close
  s = srv~accept
  call syssleep 0.3
  s~close
  s = srv~accept
  call syssleep 0.3
  s~abort
```

```output
a certificate: CERTIFICATE [certificate is not trusted]
a close: CLOSED [the peer closed the connection during the handshake]
a close unread: CLOSED [the peer closed the connection during the handshake]
a reset: CLOSED [connection reset by peer]
```

r[oosockets.tlssocket.failures.alerts]
An alert by which the other end ended the handshake or the connection has the
name `TLS_ALERT_` and the alert's name in upper case with underscores for its
blanks, `TLS_ALERT_UNKNOWN_CA` for `unknown_ca`, and the number 1000 plus the
alert's code, `1048` there; an alert this end does not know by name is
`number` and its code in words, `TLS_ALERT_NUMBER_200`. Its kind says whether
the other end refused this end's certificate: `REVOKED` for
`certificate_revoked`; `CERTIFICATE` for `bad_certificate`,
`unsupported_certificate`, `certificate_expired`, `certificate_unknown`,
`unknown_ca` and `certificate_required`; and `OTHER` for any other alert.
`certificate_required` is an alert of TLS 1.3 only: where TLS 1.2 was spoken it
is `OTHER`, as the `handshake_failure` by which a server of that version
refuses a client that sent no certificate. A TLS 1.3 client learns of a
refusal of its certificate only at its first read after the handshake, which
raises `NOTREADY`; [`failure`](r:oosockets.tcpsocket.failure) then has the
alert's items.

```rexx
nl = "0a"x
pem = ,
  "-----BEGIN CERTIFICATE-----"nl ||,
  "MIIBqjCCAVCgAwIBAgIUOVF2QPI1WoSgtW1f4btie2dI71MwCgYIKoZIzj0EAwIw"nl ||,
  "GzEZMBcGA1UEAwwQY29ycmV4eHQgZXhhbXBsZTAgFw0yNjAxMDEwMDAwMDBaGA8y"nl ||,
  "MTI2MDEwMTAwMDAwMFowGzEZMBcGA1UEAwwQY29ycmV4eHQgZXhhbXBsZTBZMBMG"nl ||,
  "ByqGSM49AgEGCCqGSM49AwEHA0IABFPxSHaDGfAWa5U/GOUMPtvWgYirFmWtDbXw"nl ||,
  "kToopadbUi7cYa/A4IcG1mNA39p2dbtX1s04fHlK+eYFh9hB0bKjcDBuMB0GA1Ud"nl ||,
  "DgQWBBRm2IWtmO6DVcEnjztOoQRB03rTRDAaBgNVHREEEzARgglsb2NhbGhvc3SH"nl ||,
  "BH8AAAEwDAYDVR0TAQH/BAIwADATBgNVHSUEDDAKBggrBgEFBQcDATAOBgNVHQ8B"nl ||,
  "Af8EBAMCB4AwCgYIKoZIzj0EAwIDSAAwRQIhAPApjOaVO/ODrhA8zk70sLNGEFqn"nl ||,
  "BYohc+5KmpahzKBCAiBlY+oUHIoWRnCmW8TisemMpsuoOwSlDfZ+s/w+CGmrVA=="nl ||,
  "-----END CERTIFICATE-----"nl ||,
  "-----BEGIN PRIVATE KEY-----"nl ||,
  "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgqYS+qVYWIWplVDhX"nl ||,
  "ViPFoZsi0kxCcgKKT+8TvM813cuhRANCAART8Uh2gxnwFmuVPxjlDD7b1oGIqxZl"nl ||,
  "rQ218JE6KKWnW1Iu3GGvwOCHBtZjQN/adnW7V9bNOHx5SvnmBYfYQdGy"nl ||,
  "-----END PRIVATE KEY-----"nl
call charout "site.pem", pem
call charout "site.pem"
srv = .TLSServerSocket~new(0, .TLSOptions~new~~certificate("site.pem"), "127.0.0.1")
reply = .Server~new~start("serve", srv)
do
  c = .TLSSocket~new("localhost", srv~localPort, , 10)
catch syntax
end
say reply~result
srv~close
junk = .file~new("site.pem")~delete
exit
::requires "oosockets.cls"
::class Server
::method serve
  use arg srv
  s = srv~accept
  s~readTimeout = 10
  do
    s~lineIn
    return "read"
  catch notready
    f = s~failure
    return f[2] f[3] f[5] f[6]
  finally
    s~close
  end
```

```output
TLS_ALERT_UNKNOWN_CA 1048 TLS CERTIFICATE
```

## What the handshake agreed on

r[oosockets.tlssocket.secure]
`secure` returns `.true` once TLS has started on the connection: for a
`TLSSocket`, for a socket a `TLSServerSocket` accepted before its handshake is
made, and after `startTLS` or `startTLSServer`. It returns `.false` for a
connection without TLS ([the plain rule](r:oosockets.tcpsocket.plain)).

r[oosockets.tlssocket.protocol]
`protocol` returns the version the handshake agreed on, `TLSv1.3` or
`TLSv1.2`, and `cipher` the cipher suite's name as IANA registers it, such as
`TLS_AES_256_GCM_SHA384`. Both return the null string where no handshake was
made.

r[oosockets.tlssocket.alpn]
`applicationProtocol` returns the application protocol the two ends agreed
on ([`TLSOptions~protocols`](r:oosockets.tlsoptions.protocols)), the null
string where either offered none. Where both offer some and none is in common,
the handshake fails with `no application protocol in common`.

r[oosockets.tlssocket.servername]
`serverName` returns the name the client asked for, without a dot at its end:
on the client, the name it was given, and the null string for an address; on
the server, the name as the client wrote it, its case kept, and the null
string where the client asked for none.

r[oosockets.tlssocket.peercertificate]
`peerCertificate` returns the other end's certificate as a
[`Certificate`](certificate.md), the same object each time, or `.nil` where
the other end presented none or no handshake was made. `peerCertificates`
returns a new array of the certificates the other end sent, its own first,
each the same object each time; it is empty where `peerCertificate` is
`.nil`.

r[oosockets.tlssocket.acceptedissuers]
`acceptedIssuers` returns, on a client, a new array of the names of the
authorities a server that asks for a client's certificate named, each as a
`Certificate`'s `subject` shows a name. It is empty on a server, and where
the server asked for no certificate or named none.

r[oosockets.tlssocket.after]
What the handshake agreed on is kept once the socket is closed: `secure`,
`protocol`, `cipher`, `applicationProtocol`, `serverName`, `peerCertificate`,
`peerCertificates` and `acceptedIssuers` answer as before.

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
srv = .TLSServerSocket~new(0, .TLSOptions~new~~certificate("site.pem"), "127.0.0.1")
reply = .Server~new~start("echo", srv)
c = .TLSSocket~new("localhost", srv~localPort, .TLSOptions~new~~trust("site.pem"), 10)
c~lineOut("hello")
say c~lineIn
c~close
say c~secure c~protocol c~serverName c~peerCertificate~subject c~state
say reply~result
srv~close
junk = .file~new("site.pem")~delete
::requires "oosockets.cls"
::class Server
::method echo
  use arg srv
  s = srv~accept
  s~readTimeout = 10
  s~lineOut(s~lineIn)
  signal on notready
  s~lineIn
notready:
  answer = s~description
  s~close
  return answer
```

```output
hello
1 TLSv1.3 localhost CN=localhost UNKNOWN
NOTREADY:EOF
```

## The stream

r[oosockets.tlssocket.held]
TLS holds output of its own: the records it has made and not written, and
before the handshake is made the bytes given to it. A write returns once they
are written too, and `flush`, `close` and `shutdownOutput` wait for them, all
within `writeTimeout`, and a socket is writable for `select` once they are
written ([the deviation rule](r:oosockets.tlssocket.deviation.253)).

r[oosockets.tlssocket.end]
The stream ends where the other end says it closes the connection (TLS's
`close_notify`) and also where it closes the connection without saying so,
once the handshake is made: the read raises `NOTREADY` and the socket's
`description` is `NOTREADY:EOF`. Bytes TLS has taken in and not handed over
count for `chars`, `available` and `select` as bytes that have come.

r[oosockets.tlssocket.close]
Once the handshake is made, `close` and `shutdownOutput` tell the other end the
connection closes before the socket's output is shut, after what was written
([the held rule](r:oosockets.tlssocket.held)); before it, they say nothing, and
the other end sees the connection end without TLS's closing message. Where the other end has gone, a `close`
that had written everything but TLS's closing message ends as a close without
TLS does, and one that had more left fails as a write whose connection failed
does ([the deviation rule](r:oosockets.tlssocket.deviation.253)). `abort` says nothing and resets the
connection. A close that waits with `linger` takes a reset the other end
answers TLS's closing message with as the other end's close.

## startTLS

r[oosockets.tlssocket.starttls]
`startTLS([serverName] [, options])` makes a connected `TCPSocket` or
`UnixSocket` TLS's client, once the handshake is made within `readTimeout`, and
returns nothing. `serverName` is the name the client asks for and
verifies by ([the name rule](r:oosockets.tlssocket.name)); where it is omitted
or `.nil`, it is the host the socket was connected to, as `string` shows it,
or a `UnixSocket`'s path. The null string and a name with a NUL are
[refused](r:oosockets.tlssocket.name.refused), the connection as it was. Any
other name that is no host name or address raises
`SYNTAX 48.4` with `not a host name or address` and closes the socket
([the deviation rule](r:oosockets.tlssocket.deviation.251)). `options` are as
`TLSSocket~new`'s. TLS that has already started on
the connection raises `SYNTAX 48.4` with `TLS has already started on this
connection`, and a socket whose input has been shut raises it with `the input
has been shut down` and the place `SOCKET`, as the socket refuses, the
connection as it was. A failed handshake, or one a
halt ends, closes the socket, and the failure names `serverName` and the port.
More than two arguments raise `SYNTAX 93.902`. Whether bytes that
`bufferOutput` kept and that were not written before `startTLS` go in clear or
through TLS is not specified.

r[oosockets.tlssocket.starttls.before]
Bytes that came before the handshake and that no `peek` answered are refused:
`startTLS` and `startTLSServer` raise `SYNTAX 48.4` with `data arrived before
the TLS handshake`, and close the socket, as they could be read as if TLS had
protected them. Bytes a `peek` answered, or that had come when it answered,
are the other end's first TLS message: `startTLSServer` gives them to the
handshake ([`startTLSServer`](r:oosockets.tlsserversocket.starttlsserver)).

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
reply = .Server~new~start("serve", srv)
s = .TCPSocket~new("127.0.0.1", srv~localPort)
s~readTimeout = 10
say s~lineIn
call syssleep 0.2
signal on syntax
s~startTLS("localhost", .TLSOptions~new~~trust("site.pem"))
syntax:
c = condition("o")
parse value c~additional[1] with what " ("
say c~code what
say s~description
srv~close
junk = .file~new("site.pem")~delete
exit
::requires "oosockets.cls"
::class Server
::method serve
  use arg srv
  s = srv~accept
  s~charOut("220 ready" || "0d0a"x || "INJECTED" || "0d0a"x)
  s~readTimeout = 5
  do
    s~read
  catch notready
  end
  s~close
```

```output
220 ready
48.4 data arrived before the TLS handshake
UNKNOWN:
```

## Deviations

r[oosockets.tlssocket.deviation.251]
A name that is no host name or address, such as `127.1`, `.example`, `a..b` or
a `UnixSocket`'s path, is refused before any handshake: `startTLS` raises
`SYNTAX 48.4` with `not a host name or address` and the place `TLS`, and closes
the socket, as a failed `startTLS` does, and `TLSSocket~new` raises the same
before it connects. ooRexx makes the handshake with such a name and checks the
certificate for it as a host name, so that the `SYNTAX 48.4` it raises says
`certificate does not match the host name` (Deviation 251).

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~readTimeout = 2
signal on syntax name started
c~startTLS("a..b")
started:
call show condition("o")
say c~description
signal on syntax name made
t = .TLSSocket~new("127.1", srv~localPort, , 2)
made:
call show condition("o")
s~close
srv~close
exit
show: procedure
  use arg co
  parse value co~additional[1] with what " ("
  say co~code what co~additional[5]
  return
::requires "oosockets.cls"
```

```output
48.4 not a host name or address TLS
UNKNOWN:
48.4 not a host name or address TLS
```

r[oosockets.tlssocket.deviation.253]
Where a write has timed out with records that TLS has made and not written,
`flush` waits for them within `writeTimeout` and raises `NOTREADY` with the
description `NOTREADY:TIMEOUT` if it cannot write them, and a `close` whose
other end has gone before they were written fails as a write whose connection
failed does, with `ERROR:ECONNRESET` and the system's words
([the held rule](r:oosockets.tlssocket.held)). ooRexx's `flush` answers
`READY:` without writing them, and its `close` answers `READY:` and loses them
(Deviation 253).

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
srv = .TLSServerSocket~new(0, .TLSOptions~new~~certificate("site.pem"), "127.0.0.1")
reply = .Server~new~start("serve", srv)
c = .TLSSocket~new("localhost", srv~localPort, .TLSOptions~new~~trust("site.pem"), 10)
c~lineOut("hi")
c~writeTimeout = 0.5
say "charOut" (c~charOut(copies("x", 8000000)) > 0) c~description
c~writeTimeout = 0.3
say "flush" c~flush c~description
call syssleep 1.5
say "close" c~close~word(1) c~description~word(1)
say reply~result
srv~close
junk = .file~new("site.pem")~delete
::requires "oosockets.cls"
::class Server
::method serve
  use arg srv
  s = srv~accept
  s~readTimeout = 10
  line = s~lineIn
  call syssleep 1
  s~close
  return "server read" line
```

```output
charOut 1 NOTREADY:TIMEOUT
flush NOTREADY:TIMEOUT NOTREADY:TIMEOUT
close ERROR:ECONNRESET ERROR:ECONNRESET
server read hi
```
