---
element: "Certificate"
kind: class
---

# Certificate

A `Certificate` of [the ooSockets package](index.md) shows what an X.509
certificate holds: whom it is for, who issued it, when it is valid, the names it
is for, and its fingerprint. The socket classes return the certificates of the
other end of a connection as `Certificate` objects, and a program makes one
from a certificate's bytes. The package reads the fields from the bytes itself,
so that they are the same on every system. A `Certificate` does not verify its
certificate: [the trust rules](r:oosockets.index.trust) say what a handshake
verifies.

r[oosockets.certificate.new]
`new(data)` returns a `Certificate` for the certificate `data` holds, taking
its string value: the DER bytes of a certificate and nothing after them, or PEM
text, of which the first `CERTIFICATE` block is taken. Text before, between and
after the blocks is passed over, and blanks and line ends within the base64. A
`data` that is neither, or whose first `CERTIFICATE` block does not hold a
certificate, raises `SYNTAX 88.917`. Fewer than one argument raise `SYNTAX
93.901`, more than one `93.902`.

```rexx
signal on syntax
c = .Certificate~new("not a certificate")
syntax:
say condition("o")~code
::requires "oosockets.cls"
```

```output
88.917
```

r[oosockets.certificate.fields]
`der` returns the certificate's DER bytes, `serial` its serial number in
upper-case hexadecimal, two digits a byte, without the zero bytes before its
first other byte (`00` for zero), and `notBefore` and `notAfter` the moments
its validity begins and ends, as `DateTime` objects in UTC. These are
attributes that cannot be assigned (`SYNTAX 97.1`).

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
c = .Certificate~new(pem)
say c~serial c~der~length
say c~notBefore~class~id c~notBefore c~notAfter
signal on syntax
c~serial = 1
syntax:
say condition("o")~code
::requires "oosockets.cls"
```

```output
0102 485
DateTime 2026-01-01T00:00:00.000000 2036-01-01T00:00:00.000000
97.1
```

r[oosockets.certificate.subject]
`subject` returns whom the certificate is for and `issuer` who issued it, each
a distinguished name in the form of RFC 4514: its parts from the last in the
certificate to the first, separated by commas, and the values of a part of
several in the certificate's order, separated by plus signs. A value is its
type and an equals sign before its text. The types `CN`, `O`, `OU`, `L`, `ST`,
`C`, `DC`, `UID`, `STREET`, `emailAddress`, `serialNumber`, `SN`, `GN`,
`title`, `initials`, `pseudonym`, `postalCode`, `businessCategory`,
`organizationIdentifier`, `jurisdictionC`, `jurisdictionST` and
`jurisdictionL` have these names; any other is its object identifier in dotted
numbers. The text of a named type's string is in UTF-8, with a backslash before
each of `"+,;<>\`, before a `#` that begins it and before a blank that begins
or ends it, and a control character written as a backslash and two
hexadecimal digits; the value of any other type, or of a named type that is not
a string, is a `#` and its whole encoding in upper-case hexadecimal. A part
with no value is left out. The text of a string that is not well formed for its
type is not specified.

r[oosockets.certificate.names]
`names` returns the subject's alternative names as a new `Array`, in the
certificate's order: DNS names, IP addresses, mail addresses and URIs. An IPv4
address is in dotted decimal and an IPv6 address in the form of RFC 5952, one
that holds an IPv4 address with that part in dotted decimal. Other kinds of
names are left out; the `Array` is empty for a certificate without any. A
certificate whose list of alternative names is not well formed is not one
(`SYNTAX 88.917` from `new`).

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
c = .Certificate~new(pem)
say c~subject
say c~issuer
n = c~names
say n~makeString("L", ", ")
n[1] = "changed"
say c~names[1]
::requires "oosockets.cls"
```

```output
CN=example.test,O=Example,C=AT
CN=example.test,O=Example,C=AT
example.test, *.example.test, 192.0.2.1
example.test
```

r[oosockets.certificate.fingerprint]
`fingerprint` returns the SHA-256 hash of the certificate's DER bytes, as 64
hexadecimal digits in upper case without separators: what
[`TLSOptions~pin`](r:oosockets.tlsoptions.pin) takes. It is an attribute that
cannot be assigned.

r[oosockets.certificate.fingerprintof]
The class method `fingerprintOf(der)` returns the SHA-256 hash of the string
value of `der` in the same form: the fingerprint of the certificate whose DER
bytes it is. Fewer than one argument raise `SYNTAX 93.901`, more than one
`93.902`.

```rexx
say .Certificate~fingerprintOf("abc")
::requires "oosockets.cls"
```

```output
BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD
```

r[oosockets.certificate.pem]
`pem` returns the certificate as PEM text: a `-----BEGIN CERTIFICATE-----`
line, the DER bytes in base64 in lines of 64 characters, and an `-----END
CERTIFICATE-----` line, each line ending in a line feed. `new` and
[`TLSOptions~trust`](r:oosockets.tlsoptions.trust) read it back as the same
certificate.

r[oosockets.certificate.string]
`string` returns the subject, so that a `Certificate` reads as whom it is for
where a string is wanted. The class has no `makeString` (`SYNTAX 97.1`).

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
c = .Certificate~new(pem)
say "for:" c
say (c~pem == pem) (.Certificate~new(c~der)~fingerprint == c~fingerprint)
say c~fingerprint
::requires "oosockets.cls"
```

```output
for: CN=example.test,O=Example,C=AT
1 1
6452CE7D4CF3B2C63696DA5425E00DCD1813580212E67DFFAAEBE499360CFD06
```
