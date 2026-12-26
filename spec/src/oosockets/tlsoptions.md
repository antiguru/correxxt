---
element: "TLSOptions"
kind: class
deviations: [249]
---

# TLSOptions

A `TLSOptions` of [the ooSockets package](index.md) holds the settings of a TLS
or DTLS connection, for either end: which certificates are trusted, which
certificates this end presents, whether a server asks its clients for one,
which fingerprints a client pins, which application protocols this end speaks,
and which versions of the protocol it takes. The socket classes read the settings
when they make a connection; [the trust rules](r:oosockets.index.trust) say how
the certificates are verified with them. No setting turns the verification off.

r[oosockets.tlsoptions.new]
`new` returns a `TLSOptions` that trusts no certificate explicitly, so that the
system decides ([the system rule](r:oosockets.index.trust.system)), has no
certificate of its own, pins nothing, has no revocation list, speaks no
application protocol, has
`clientCertificate` `none`, `minVersion` `1.2` and `maxVersion` `1.3`. It
takes no argument, and one raises `SYNTAX 93.902` ([the rule
below](r:oosockets.tlsoptions.noargs)).

```rexx
o = .TLSOptions~new
say o~clientCertificate o~minVersion o~maxVersion
say o~trusted~items o~pins~items o~protocols~items
::requires "oosockets.cls"
```

```output
none 1.2 1.3
0 0 0
```

r[oosockets.tlsoptions.copy]
A copy of a `TLSOptions` (`copy`) has the settings the original has when it
is made, all of them its own: what `trust`, `certificate`, `pin` or
`revocationList` adds to either afterwards is not in the other, and assigning `clientCertificate`,
`minVersion`, `maxVersion` or `protocols` in the copy does not change the
original, nor the other way round.

```rexx
o = .TLSOptions~new
o~minVersion = "1.3"
o~protocols = .array~of("h2")
o~pin(copies("A", 64))
c = o~copy
c~minVersion = "1.2"
c~maxVersion = "1.2"
c~protocols = .array~of("h2", "http/1.1")
c~clientCertificate = "require"
c~pin(copies("B", 64))
o~pin(copies("C", 64))
say o~minVersion o~maxVersion o~protocols~items o~clientCertificate o~pins~items
say c~minVersion c~maxVersion c~protocols~items c~clientCertificate c~pins~items
say c~pins[2]
::requires "oosockets.cls"
```

```output
1.3 1.3 1 none 2
1.2 1.2 2 require 2
BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
```

## Certificates trusted

r[oosockets.tlsoptions.trust]
`trust(file [, password])` adds the certificates of a file to those trusted
explicitly, in the file's order, and returns nothing: a cascading message
(`~~`) sets it where the options are made. Once any is trusted so, only those count, and the system's trusted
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
o~trust("no-such-file.pem")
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
o = .TLSOptions~new~~trust("ca.pem")~~trust("ca.pem")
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
first one, and the certificates that issued it. A keystore that holds a
certificate that cannot be read is damaged and cannot be read. A keystore's
or a key's encryption other than PBES2 with PBKDF2 and AES, such as the older
PKCS#12 encryptions and the encryption of a PEM key named in `Proc-Type` and
`DEK-Info` lines
([the rule below](r:oosockets.tlsoptions.key.legacy)), cannot be read.
A keystore, or an encrypted key in PEM text, whose key derivations together
take more than 10,000,000 iterations of their hash cannot be read either, as
a file made to stall its reader
([the deviation rule](r:oosockets.tlsoptions.deviation.249)). Every
derivation the reading makes counts, a second one of a keystore's MAC too,
which a keystore read with the null string as its password may need, and a
derivation that makes more than one hash's output counts its iterations once
for each. A DER file holds no key, and a password is not used for a file that
is not encrypted.

r[oosockets.tlsoptions.files.errors]
A file that cannot be used raises `SYNTAX 48.4` with `cannot use`, the file
name as it was given, a colon and what is wrong, as what failed: `no such file
or directory`, `permission denied`, `not a certificate file (PEM, DER or
PKCS#12)`, `no certificate in the file`, `no private key in the file`, `cannot
read the private key`, `the private key is not the certificate's`, `wrong
password for the PKCS#12 file`, `cannot read the PKCS#12 file`, and for
[`revocationList`](r:oosockets.tlsoptions.revocationlist) `no revocation list
in the file`, `a delta revocation list is not taken`, `an indirect revocation
list is not taken`, `cannot read the revocation list`; where more
can be said, it follows after a colon, and the words after that colon are not
specified. The condition's other items of `ADDITIONAL` are the null string,
`0`, the null string, `TLS` and the [kind](r:oosockets.index.errors.kind)
`OTHER`.

```rexx
signal on syntax
o = .TLSOptions~new~~certificate("")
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
[OTHER]
```

## This end's certificates

r[oosockets.tlsoptions.certificate]
`certificate(file [, password [, names]])` adds a certificate this end
presents, with its private key and the certificates that issued it, read from a
file as [the files rule](r:oosockets.tlsoptions.files) says, and returns
nothing. A server needs one; a client presents one only to a server that asks.
A file that cannot be used, or whose key is not that of its first certificate,
raises [the files' error](r:oosockets.tlsoptions.files.errors). The arguments
are checked before the file is read, so that `names` that are not DNS names
raise their error whatever the file holds, as in the example, whose file is not
there. Fewer than one argument raise `SYNTAX 93.901`, more than three `93.902`.

```rexx
signal on syntax
o = .TLSOptions~new~~certificate("c3zqnone.pem", "", "not a name!")
say "made"
exit
syntax: say condition("o")~code
::requires "oosockets.cls"
```

```output
88.917
```

> ooRexx's `certificate` takes a fourth argument, a file with an OCSP response
> that a server staples to its certificate, which correxxt does not implement
> yet (#1954), so a fourth argument raises `SYNTAX 93.902` here.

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

r[oosockets.tlsoptions.identity]
`identity` is a method of the package's own, a `PACKAGE` method of
`TLSOptions`: code outside the package that sends it raises `SYNTAX 97.3`
([the access rule](r:dir.method.access)), so that a program given a
`TLSOptions` cannot read from it what `certificate` was given. What it returns
to the package is not specified.

```rexx
signal on syntax
o = .TLSOptions~new
say o~identity
syntax:
say condition("o")~code
::requires "oosockets.cls"
```

```output
97.3
```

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
`minVersion` to `maxVersion`; it verifies its server's certificate by [the trust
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
Assigning it takes [a version](r:oosockets.tlsoptions.versions); anything else
raises `SYNTAX 88.916`, and a version newer than `maxVersion` raises `SYNTAX
88.917`, both leaving the setting as it was. Both ends take the versions from
`minVersion` to `maxVersion`, and a handshake with an end that takes none of
them fails ([the failure rule](r:oosockets.tlssocket.failures)).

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

r[oosockets.tlsoptions.maxversion]
`maxVersion` returns the newest version of the protocol spoken, `1.3` or
`1.2`. Assigning it takes [a version](r:oosockets.tlsoptions.versions);
anything else raises `SYNTAX 88.916`, and a version older than `minVersion`
raises `SYNTAX 88.917`, both leaving the setting as it was. With `1.2`, a
client speaks TLS 1.2 with a server that has TLS 1.3 too, and a server with a
client that has it.

```rexx
o = .TLSOptions~new
o~maxVersion = "1.2"
say o~minVersion o~maxVersion
signal on syntax
o~minVersion = "1.3"
syntax:
c = condition("o")
say c~code c~additional[2]
say o~minVersion o~maxVersion
::requires "oosockets.cls"
```

```output
1.2 1.2
88.917 must not be above maxVersion (1.2); found 1.3
1.2 1.2
```

r[oosockets.tlsoptions.versions]
A version is given as its number, `1.2` or `1.3`, alone or after `TLS` or
`DTLS` and maybe a `v`, these letters in any case, so that what `protocol`
returns ([the protocol rule](r:oosockets.tlssocket.protocol)) can be given
back: `TLSv1.3`, `tls1.3` and `DTLSv1.3` are `1.3`. Nothing else is a
version, blanks around it included, and `minVersion` and `maxVersion` return
the number alone.

```rexx
o = .TLSOptions~new
do v over "TLSv1.3", "tls1.2", "DTLSv1.3", "TLS 1.3", "v1.3"
  do
    o~maxVersion = v
    say v "->" o~maxVersion
  catch c = syntax
    say v "->" c~code
  end
end
::requires "oosockets.cls"
```

```output
TLSv1.3 -> 1.3
tls1.2 -> 1.2
DTLSv1.3 -> 1.3
TLS 1.3 -> 88.916
v1.3 -> 88.916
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
nothing: a client then takes only a server whose certificate, verified as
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

## Revocation lists

r[oosockets.tlsoptions.revocationlist]
`revocationList(file)` adds the revocation lists of a file to those the
verification checks the other end's certificates against, and returns nothing.
The file is PEM text, whose every `X509 CRL` block is a list, or the DER bytes
of one list; a relative file name is taken from the current directory. Each
list must be a complete one: a delta list, and an indirect list, which names
certificates its issuer did not issue, are refused. A file that holds no list,
or a list that cannot be read or is refused, raises [the files'
error](r:oosockets.tlsoptions.files.errors), and none of the file's lists is
added. Fewer than one argument raise `SYNTAX 93.901`, more than one `93.902`.

```rexx
nl = "0a"x
crl = "-----BEGIN X509 CRL-----"nl ||,
  "MIGxMFkCAQEwCgYIKoZIzj0EAwIwGDEWMBQGA1UEAwwNZXhhbXBsZSBsaXN0cxcN"nl ||,
  "MjYwMTAxMDAwMDAwWhgPMjEyNjExMjcxNDU4MjVaoA4wDDAKBgNVHRQEAwIBEDAK"nl ||,
  "BggqhkjOPQQDAgNIADBFAiEAt9mDULJbsoWM3n6/OCocz1uXEII05MGSeLOMmznw"nl ||,
  "HTECICARqZk19bZJDHYNDgjqIPYPal922j/dudfb/O9/RViZ"nl ||,
  "-----END X509 CRL-----"nl
call charout "lists.pem", crl
call charout "lists.pem"
o = .TLSOptions~new~~revocationList("lists.pem")
say o
signal on syntax
o~revocationList("no-such-file.crl")
syntax:
say condition("o")~code condition("o")~additional[1]
::requires "oosockets.cls"
```

```output
TLS 1.2-1.3, trust: system, 1 revocation list, stapling: request
48.4 cannot use no-such-file.crl: no such file or directory
```

r[oosockets.tlsoptions.revocationlist.check]
The lists are checked where certificates are [trusted
explicitly](r:oosockets.index.trust.explicit): a client checks its server's
chain against them, and a server that asks its clients for a certificate
checks a client's. A certificate of the chain that a list of its issuer
names is revoked: the handshake fails with the words `certificate is revoked`
and the [kind](r:oosockets.index.errors.kind) `REVOKED`. A list of the
issuer whose signature the issuer's key does not verify fails the handshake
with the words `revocation list is not valid` and the kind `CERTIFICATE`. A
certificate whose issuer has no list given is not revoked, and a list is used
whatever its dates say. Where the system decides what is trusted ([the
system rule](r:oosockets.index.trust.system)), and for a certificate taken as
[the other end's itself](r:oosockets.index.trust.exact), the lists are not
checked.

> ooRexx's ooSockets documents more of revocation lists than this page
> specifies, and correxxt does not implement it (#1954): delta and indirect
> lists, with the certificates of an indirect list's issuers in the file;
> `RevocationList` objects, which `revocationList` also takes, and
> `revocationLists`, which returns them; a file read again when it changes; the
> refusal of a list that has expired, or whose issuer's certificate is at hand
> and does not verify its signature; the five items that `ADDITIONAL` adds for
> a certificate a list revokes; and the words of these failures.

## The settings in a line

r[oosockets.tlsoptions.string]
`string` returns the settings in a line, for a message or a log, with no file
name and no password in it. Its parts are separated by a comma and a blank, in
this order: `TLS` and the versions, `1.2-1.3` from `minVersion` to
`maxVersion`, or the one version where both are the same; `trust: system`
where nothing is trusted explicitly, else `trust:` and the count of the
certificates trusted; `own:` and the count of this end's certificates, where it
has any; `client certificate:` and the `clientCertificate` setting, where it is
not `none`; the count of the calls of `revocationList`, where there are any;
`stapling: request`; the count of the pins, where there are any;
and `protocols:` and the application protocols separated by blanks, where there
are any. A count is a number and `certificate`, `revocation list` or `pin`,
with an `s` after it
for any count but one. It takes no argument; one raises `SYNTAX 93.902` ([the
rule below](r:oosockets.tlsoptions.noargs)).

```rexx
o = .TLSOptions~new
say o
o~maxVersion = "1.2"
o~clientCertificate = "require"
o~protocols = .array~of("h2", "http/1.1")
o~~pin(copies("A", 64))~~pin(copies("B", 64))
say o
::requires "oosockets.cls"
```

```output
TLS 1.2-1.3, trust: system, stapling: request
TLS 1.2, trust: system, client certificate: require, stapling: request, 2 pins, protocols: h2 http/1.1
```

## The TLS library

r[oosockets.tlsoptions.opensslversion]
The class method `openSSLVersion` returns the version of the OpenSSL that the
package runs with, and `.nil` when it runs without OpenSSL. correxxt's TLS is
its own, so that it returns `.nil`. It takes no argument; one raises
`SYNTAX 93.902`. The wording of a text of the package that names the TLS
library is unspecified, as [the text of an error](r:conv.error.text) is.

```rexx
say .TLSOptions~openSSLVersion == .nil
::requires "oosockets.cls"
```

```output no-oracle
1
```

r[oosockets.tlsoptions.noargs]
A method of the package that takes no arguments raises `SYNTAX 93.902` when
given one, as [the TCPSocket rule](r:oosockets.tcpsocket.noargs) has it.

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

r[oosockets.tlsoptions.key.legacy]
A private key in PEM text encrypted in the older way, which `Proc-Type` and
`DEK-Info` lines before its base64 name, cannot be read on any system: it
raises [the files' error](r:oosockets.tlsoptions.files.errors) with `cannot
read the private key`, whatever the password.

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
o = .TLSOptions~new~~certificate("legacy.pem", "test")
say "made"
signal done
syntax:
c = condition("o")
parse value c~additional[1] with ": " what ":"
say c~code what
done:
junk = .file~new("legacy.pem")~delete
::requires "oosockets.cls"
```

```output
48.4 cannot read the private key
```

## Deviations

r[oosockets.tlsoptions.deviation.249]
A keystore or an encrypted key whose key derivations together take more than
10,000,000 iterations of their hash cannot be read
([the budget](r:oosockets.tlsoptions.files)): the read raises [the files'
error](r:oosockets.tlsoptions.files.errors) with `cannot read the PKCS#12 file`
for a keystore, `cannot read the private key` for a key. ooRexx reads such a
file, however long the derivations take, so that the example below prints
`made 1` there (Deviation 249). The keystore of the example
holds one certificate and its derivations take 10,000,001 iterations.

```rexx
hex = ,
  "3082031b020103308202c706092a864886f70d010701a08202b8048202b43082" ||,
  "02b0308202ac06092a864886f70d010706a082029d3082029902010030820292" ||,
  "06092a864886f70d010701306106092a864886f70d01050d3054303306092a86" ||,
  "4886f70d01050c3026041035924113840046399ee81dc7da74c1ee0204009896" ||,
  "81300c06082a864886f70d02090500301d060960864801650304012a04100f6f" ||,
  "391bbb662eafcecb4ca277f9899d80820220a0cfcf15e59e75d84122f9caff59" ||,
  "4d93da5632e60d8dec3df433bed9e4ab553b5df7f22b8d1960db2edb5069edc6" ||,
  "437bafcaea9f7587de82621f1f8c0125fc437bacb43e3d4997476adbed7c8bbc" ||,
  "ad6cb84e8e0f41b4e7addc7c926cd23a28d06e04c71841b9482c6a4c8b4285e8" ||,
  "fc2dda5eae282cd37bba4551eaab9b13e2691d160063497521929d1b183b66eb" ||,
  "d226a8651ebb494766c4448ea93d45dadbfbad13535edb8ae38f9f717d605dfe" ||,
  "4bd3ed0ed8690dae301e04d3e3ef222b8ac0a0e111dde4e6b08630507c51f9ed" ||,
  "04715d918504404649b430b1023a42d8483c70872a7c8124a717579519491ed7" ||,
  "166fbdd2cfc65620d8b524851d76b7eb3a8adbd7b7da5b2755f284966cdc08f4" ||,
  "e165fb6df6a8a7ce0103a807066a376cea4ec4389597ada778a07eacf39f4dda" ||,
  "1306efde381e7d131d51964feea6c7683bff31f567814181553832a33a418796" ||,
  "0e30053e7e7998beafaefe59262d6916fd9d944ac40217f55f8396c0844e8288" ||,
  "6447b2b035ba95aad51a667fd2b1a5575b1dcaa05c503625366d268c80f6ae0d" ||,
  "6006130d6d575e2a46e5c861f7217f6223703ef56e99d6b10688418959db5499" ||,
  "9e6c51786cef969cf6fe9805c0b98888db5915ae59141837227147d8f7960ca9" ||,
  "57bdbf2f2fb63eaf1b123171380fecb3e5dd9c7332f63209ebee89cff3075274" ||,
  "8585f6a815ae33cb090ced76abad0207311fc5cafe64cf6fa0f7e276a1db3dbd" ||,
  "bca3c713f3428808bc1351d0b13aadd92e6b304b3031300d0609608648016503" ||,
  "0402010500042004cd03aec681431af68a9f98797fba4fc93f2fa9f056b8796b" ||,
  "f5019b8abfa7ce0410d91973a13edf363106ee67c5873a113b020400989681"
call charout "costly.p12", x2c(hex)
call charout "costly.p12"
signal on syntax
o = .TLSOptions~new~~trust("costly.p12", "test")
say "made" o~trusted~items
signal done
syntax:
c = condition("o")
parse value c~additional[1] with ": " what ":"
say c~code what
done:
junk = .file~new("costly.p12")~delete
::requires "oosockets.cls"
```

```output
48.4 cannot read the PKCS#12 file
```
