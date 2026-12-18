---
element: "TLSOptions"
kind: class
deviations: [223, 241]
---

# TLSOptions

A `TLSOptions` of [the ooSockets package](index.md) holds the settings of a TLS
or DTLS connection, for either end: which certificates are trusted, which
certificates this end presents, whether a server asks its clients for one,
which fingerprints a client pins, which application protocols this end speaks,
and the oldest protocol version it takes. The socket classes read the settings
when they make a connection; [the trust rules](r:oosockets.index.trust) say how
the certificates are verified with them. No setting turns the verification off.

r[oosockets.tlsoptions.new]
`new` returns a `TLSOptions` that trusts no certificate explicitly, so that the
system decides ([the system rule](r:oosockets.index.trust.system)), has no
certificate of its own, pins nothing, speaks no application protocol, has
`clientCertificate` `none` and `minVersion` `1.2`. It takes no argument, and
one raises `SYNTAX 93.902` ([the deviation
rule](r:oosockets.tlsoptions.deviation.223)).

```rexx
o = .TLSOptions~new
say o~clientCertificate o~minVersion
say o~trusted~items o~pins~items o~protocols~items
::requires "oosockets.cls"
```

```output
none 1.2
0 0 0
```

r[oosockets.tlsoptions.copy]
A copy of a `TLSOptions` (`copy`) shares with the original the certificates
trusted, the certificates of its own and the pins: what `trust`,
`certificate` or `pin` adds to either, before the copy was made or after, is
held by both. The copy has its own `clientCertificate`, `minVersion` and
`protocols`: assigning one of them in the copy does not change the original,
nor the other way round.

```rexx
o = .TLSOptions~new
o~minVersion = "1.3"
o~protocols = .array~of("h2")
o~pin(copies("A", 64))
c = o~copy
c~minVersion = "1.2"
c~protocols = .array~of("h2", "http/1.1")
c~clientCertificate = "require"
c~pin(copies("B", 64))
o~pin(copies("C", 64))
say o~minVersion o~protocols~items o~clientCertificate o~pins~items
say c~minVersion c~protocols~items c~clientCertificate c~pins~items
say c~pins[2]
::requires "oosockets.cls"
```

```output
1.3 1 none 3
1.2 2 require 3
BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
```

## Certificates trusted

r[oosockets.tlsoptions.trust]
`trust(file [, password])` adds the certificates of a file to those trusted
explicitly, in the file's order, and returns the receiver, so that calls can be
chained. Once any is trusted so, only those count, and the system's trusted
certificates do not ([the explicit rule](r:oosockets.index.trust.explicit)). A
client verifies its server's certificate with them; a server that asks its
clients for a certificate verifies theirs with them. A certificate trusted
twice is held twice. The file is one of [the files
rule](r:oosockets.tlsoptions.files)'s, read with `password`, the null string
where it is omitted; a file that cannot be used raises [the files'
error](r:oosockets.tlsoptions.files.errors). Fewer than one argument raise
`SYNTAX 93.901`, more than two `93.902`.

```rexx
signal on syntax
o = .TLSOptions~new
say o~trust("no-such-file.pem") == o
syntax:
c = condition("o")
say c~code c~additional[1]
::requires "oosockets.cls"
```

```output
48.4 cannot use no-such-file.pem: no such file or directory
```

r[oosockets.tlsoptions.trusted]
`trusted` returns the certificates trusted explicitly, each its DER bytes, in
the order they were added, as a new `Array`; it is empty where the system
decides.

```rexx
nl = "0a"x
pem = "-----BEGIN CERTIFICATE-----"nl ||,
  "MIIB4TCCAYagAwIBAgICAQIwCgYIKoZIzj0EAwIwNjELMAkGA1UEBhMCQVQxEDAO"nl ||,
  "BgNVBAoMB0V4YW1wbGUxFTATBgNVBAMMDGV4YW1wbGUudGVzdDAeFw0yNjAxMDEw"nl ||,
  "MDAwMDBaFw0zNjAxMDEwMDAwMDBaMDYxCzAJBgNVBAYTAkFUMRAwDgYDVQQKDAdF"nl ||,
  "eGFtcGxlMRUwEwYDVQQDDAxleGFtcGxlLnRlc3QwWTATBgcqhkjOPQIBBggqhkjO"nl ||,
  "PQMBBwNCAAS9JGqcMJT1rwkKsubTdnu+NWUQSgFYCrWlhq4ol3OCBTsWDawL1JdM"nl ||,
  "xAbscQOli3rSQs5fL+fFLRZWdB7LUytpo4GDMIGAMB0GA1UdDgQWBBQ8odVW0xqk"nl ||,
  "qL25gOj3yEaX0pBj2DAfBgNVHSMEGDAWgBQ8odVW0xqkqL25gOj3yEaX0pBj2DAP"nl ||,
  "BgNVHRMBAf8EBTADAQH/MC0GA1UdEQQmMCSCDGV4YW1wbGUudGVzdIIOKi5leGFt"nl ||,
  "cGxlLnRlc3SHBMAAAgEwCgYIKoZIzj0EAwIDSQAwRgIhAPSNUO84BZFT6XChEIdl"nl ||,
  "od2wdzvaf2ypxFtTgldRMEO3AiEAgHbggUTqmAcZ9FxZ6nJ0kjYUYwJEAf6UJhDy"nl ||,
  "2GiDCj8="nl ||,
  "-----END CERTIFICATE-----"nl
call charout "ca.pem", pem
call charout "ca.pem"
o = .TLSOptions~new~trust("ca.pem")~trust("ca.pem")
t = o~trusted
say t~items .Certificate~new(t[1])~subject
::requires "oosockets.cls"
```

```output
2 CN=example.test,O=Example,C=AT
```

## Files

r[oosockets.tlsoptions.files]
`trust` and `certificate` read a file of one of three forms, told apart by its
contents: PEM text, with blocks of certificates and keys; the DER bytes of one
certificate; or a PKCS#12 keystore. A relative file name is taken from the
current directory. In PEM text, `trust` takes every `CERTIFICATE` block up to
the first that does not hold a certificate; `certificate` takes those
certificates, the first being this end's and the others those that issued it,
and the first private key block, of one of the forms `PRIVATE KEY` (PKCS#8),
`ENCRYPTED PRIVATE KEY` (PKCS#8 encrypted with the password, by PBES2 with
PBKDF2 and AES), `RSA PRIVATE KEY` (PKCS#1) or `EC PRIVATE KEY` (SEC1). A
keystore is read with the password: its certificates for `trust`, and for
`certificate` its key with the certificate of the same local key ID, else its
first one, and the certificates that issued it. A keystore's or a key's
encryption other than PBES2 with PBKDF2 and AES, such as the older PKCS#12
encryptions and the encryption of a PEM key named in `Proc-Type` and `DEK-Info`
lines ([the deviation rule](r:oosockets.tlsoptions.deviation.241)), cannot be
read. A keystore, or an encrypted key in PEM text, whose key derivations
together take more than 10,000,000 iterations of their hash cannot be read
either, as a file made to stall its reader. Every derivation the reading makes
counts, a second one of a keystore's MAC too, which a keystore read with the
null string as its password may need, and a derivation that makes more than
one hash's output counts its iterations once for each. A DER
file holds no key, and a password is not used for a file that is not
encrypted.

r[oosockets.tlsoptions.files.errors]
A file that cannot be used raises `SYNTAX 48.4` with `cannot use`, the file
name as it was given, a colon and what is wrong, as what failed: `no such file
or directory`, `permission denied`, `not a certificate file (PEM, DER or
PKCS#12)`, `no certificate in the file`, `no private key in the file`, `cannot
read the private key`, `the private key is not the certificate's`, `wrong
password for the PKCS#12 file`, `cannot read the PKCS#12 file`; where more
can be said, it follows after a colon, and the words after that colon are not
specified. The condition's other items of `ADDITIONAL` are the null string,
`0`, the null string and `TLS`.

```rexx
signal on syntax
o = .TLSOptions~new~certificate("")
syntax:
do item over condition("o")~additional
  say "["item"]"
end
::requires "oosockets.cls"
```

```output
[cannot use : no such file or directory]
[]
[0]
[]
[TLS]
```

## This end's certificates

r[oosockets.tlsoptions.certificate]
`certificate(file [, password [, names]])` adds a certificate this end
presents, with its private key and the certificates that issued it, read from a
file as [the files rule](r:oosockets.tlsoptions.files) says, and returns the
receiver. A server needs one; a client presents one only to a server that asks.
A file that cannot be used, or whose key is not that of its first certificate,
raises [the files' error](r:oosockets.tlsoptions.files.errors), before `names`
is checked. Fewer than one argument raise `SYNTAX 93.901`, more than three
`93.902`.

r[oosockets.tlsoptions.certificate.names]
`names` gives the host names a server presents the certificate for: a string,
or an `Array` of strings, each item's string value; `.nil` is as if it were
omitted. A name is a DNS name, labels of letters, digits and hyphens separated
by dots, of at most 253 characters without a dot at its end, which is allowed;
a name may begin with `*.`, which stands for any one label. Anything else
raises `SYNTAX 88.917`, as does an empty `Array`. Without `names`, the
certificate is for the DNS names among its own [alternative
names](r:oosockets.certificate.names). A name matches a host name that is the
same, or, for `*.` and the rest, a host name of one label more before the same
rest; names are compared without regard to case, and without a dot at their
end.

r[oosockets.tlsoptions.certificate.sni]
A server with several certificates presents to each client the one for the host
name the client asked for in its handshake: the first whose names hold the
name itself, else the first with a name that begins with `*.` and matches it,
else the first certificate added. A client that asked for no name, as one that
connects to an address, gets the first.

r[oosockets.tlsoptions.certificate.client]
A client with several certificates presents to a server that asks the first
whose chain, its own certificate or one that issued it, has a subject or an
issuer the server named
([the issuers rule](r:oosockets.tlsoptions.clientcertificate.issuers)); the
first added where none has, or the server named none.

## Clients' certificates

r[oosockets.tlsoptions.clientcertificate]
`clientCertificate` returns whether a server asks its clients for a
certificate: `none`, `request` or `require`, in lower case. Assigning it takes
these words in any case, and anything else raises `SYNTAX 88.916`. A server
with `request` asks, and takes a client that presents none; with `require`, a
client that presents none fails the handshake, with the words `the client sent
no certificate`. A certificate a client presents is verified either way, with
the certificates trusted explicitly only, and one that does not verify fails
the handshake. The setting does nothing for a client.

```rexx
o = .TLSOptions~new
o~clientCertificate = "Require"
say o~clientCertificate
signal on syntax
o~clientCertificate = "optional"
syntax:
say condition("o")~code o~clientCertificate
::requires "oosockets.cls"
```

```output
require
88.916 require
```

r[oosockets.tlsoptions.clientcertificate.issuers]
A server that asks for a certificate names to the client the subjects of the
certificates it trusts, in their order.

## The client and the server

r[oosockets.tlsoptions.client]
A client offers the protocols of `protocols`, and the versions from
`minVersion` on; it verifies its server's certificate by [the trust
rules](r:oosockets.index.trust) and then by its pins, and presents a
certificate of its own only to a server that asks for one.

r[oosockets.tlsoptions.server]
Settings that cannot make a server are refused by the class that would make it,
in this order: settings without a certificate of their own raise `SYNTAX
88.917`, settings with a pin `88.938`, and settings that ask for clients'
certificates but trust no certificate explicitly `88.938`.

## Versions and protocols

r[oosockets.tlsoptions.minversion]
`minVersion` returns the oldest version of the protocol taken, `1.2` or `1.3`.
Assigning it takes the string `1.2` or `1.3` as written, and anything else
raises `SYNTAX 88.916`. Both ends take the versions from it on, up to 1.3.

```rexx
o = .TLSOptions~new
o~minVersion = 1.3
say o~minVersion
signal on syntax
o~minVersion = "1.30"
syntax:
say condition("o")~code o~minVersion
::requires "oosockets.cls"
```

```output
1.3
88.916 1.3
```

r[oosockets.tlsoptions.protocols]
`protocols` returns the application protocols this end speaks (ALPN), the
preferred first, as a new `Array`. Assigning it takes an `Array`, each item's
string value a name of 1 to 255 bytes, empty slots left out; what is not an
`Array` raises `SYNTAX 88.914`, a name of another length `88.917`. The `Array`
is copied. A client offers the protocols; a server picks the first of its own
that the client offers. A client that offers protocols none of which the
server speaks fails the handshake; where one end has none, no protocol is
picked.

```rexx
o = .TLSOptions~new
a = .array~of("h2", "http/1.1")
o~protocols = a
a[1] = "spdy"
say o~protocols~makeString("L", ",")
signal on syntax
o~protocols = "h2"
syntax:
say condition("o")~code
::requires "oosockets.cls"
```

```output
h2,http/1.1
88.914
```

## Pins

r[oosockets.tlsoptions.pin]
`pin(fingerprint)` pins the SHA-256 fingerprint of a certificate and returns
the receiver: a client then takes only a server whose certificate, verified as
ever, has one of the fingerprints pinned, and fails the handshake with the
words `certificate is not one of those pinned` otherwise. The fingerprint is
64 hexadecimal digits in either case once any blanks, tabs and colons are
dropped, wherever they are, at its ends too; anything else raises `SYNTAX
88.917`. A server cannot have pins ([the server
rule](r:oosockets.tlsoptions.server)).

r[oosockets.tlsoptions.pins]
`pins` returns the fingerprints pinned, in the order pinned, each 64
hexadecimal digits in upper case without separators, as a new `Array`.

```rexx
o = .TLSOptions~new
o~pin(":ab:cd" copies("0", 60) "09"x)
say o~pins[1]
signal on syntax
o~pin(copies("0", 63))
syntax:
say condition("o")~code o~pins~items
::requires "oosockets.cls"
```

```output
ABCD000000000000000000000000000000000000000000000000000000000000
88.917 1
```

## The TLS library

r[oosockets.tlsoptions.opensslversion]
The class method `openSSLVersion` returns `.nil`: the package uses no OpenSSL.
It takes no argument; one raises `SYNTAX 93.902`.

## Deviations

r[oosockets.tlsoptions.deviation.223]
A method of the package that takes no arguments raises `SYNTAX 93.902` when
given one, as [the TCPSocket rule](r:oosockets.tcpsocket.deviation.223) has
it. ooRexx ignores an argument of `TLSOptions~new`, so that the example below
prints `made 1.2` there ([Deviation 223](../deviations.md)).

```rexx
signal on syntax
o = .TLSOptions~new("1.3")
say "made" o~minVersion
exit
syntax:
say condition("o")~code
::requires "oosockets.cls"
```

```output
93.902
```

r[oosockets.tlsoptions.deviation.241]
A private key in PEM text encrypted in the older way, which `Proc-Type` and
`DEK-Info` lines before its base64 name, cannot be read on any system: it
raises [the files' error](r:oosockets.tlsoptions.files.errors) with `cannot
read the private key`, whatever the password. ooRexx refuses such a key on
Windows only and reads it elsewhere, so that the example below prints `made`
there ([Deviation 241](../deviations.md)).

```rexx
nl = "0a"x
pem = ,
  "-----BEGIN CERTIFICATE-----"nl ||,
  "MIIBdTCCARygAwIBAgIBQTAKBggqhkjOPQQDAjAZMRcwFQYDVQQDDA5sZWdhY3ku"nl ||,
  "ZXhhbXBsZTAgFw0yNjAxMDEwMDAwMDBaGA8yMTI2MDEwMTAwMDAwMFowGTEXMBUG"nl ||,
  "A1UEAwwObGVnYWN5LmV4YW1wbGUwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAR7"nl ||,
  "GdDg6o7vQQlTiknyyX99Zh9QRK8IMxgsDLikPdW4EQKO6wOAUg8DGVjxNhoX+Tfw"nl ||,
  "p2lGygGnnQoSInCW7rKTo1MwUTAdBgNVHQ4EFgQU0sMwvg/81aUaT/YXQY0dO2Pi"nl ||,
  "0OIwHwYDVR0jBBgwFoAU0sMwvg/81aUaT/YXQY0dO2Pi0OIwDwYDVR0TAQH/BAUw"nl ||,
  "AwEB/zAKBggqhkjOPQQDAgNHADBEAiAEt5S91AtopzRKvecUjy7modAuW4cMMKBo"nl ||,
  "8+RI4jL6RwIgbajgBt19ePuh64dag4UauMU/f0mojh0CHd3P5qw3ytQ="nl ||,
  "-----END CERTIFICATE-----"nl ||,
  "-----BEGIN EC PRIVATE KEY-----"nl ||,
  "Proc-Type: 4,ENCRYPTED"nl ||,
  "DEK-Info: AES-128-CBC,54DF92A75043D5B5D50EEAFC1E32B2CE"nl ||,
  ""nl ||,
  "hsQaXzdL/6gfoIqTJaOE6ERTA0tSnA1mZlQLdaXHppNudF9leLu8EvZpIo9ojSb8"nl ||,
  "nSBa7rhQKGM6V9fOrxfOkQXhAqJlq/81YXAqYQtNvudcHIv+PlOxcwaeAoi62fwa"nl ||,
  "QdyJhz5xQ4I5fvRMROUAQk3IsosSqQNKsT6U/gpJHOo="nl ||,
  "-----END EC PRIVATE KEY-----"nl
call charout "legacy.pem", pem
call charout "legacy.pem"
signal on syntax
o = .TLSOptions~new~certificate("legacy.pem", "test")
say "made"
exit
syntax:
c = condition("o")
parse value c~additional[1] with ": " what ":"
say c~code what
::requires "oosockets.cls"
```

```output
48.4 cannot read the private key
```
