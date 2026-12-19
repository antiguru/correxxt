#!/bin/sh
# Makes the certificates, keys and keystores the unit tests of
# src/builtin/oosockets/tls/ read. Run from this directory; it overwrites
# them. The keys are for these tests only.
set -eu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
long="-not_before 20260101000000Z -not_after 21260101000000Z"

ca() { # name subject serial
  openssl req -x509 -newkey rsa:2048 -nodes -keyout "$work/$1.key" -subj "$2" -set_serial "$3" \
    -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign \
    $long -out "$1.pem" 2>/dev/null
}

leaf() { # name subject ca serial extensions [validity]
  openssl req -newkey rsa:2048 -nodes -keyout "$work/$1.key" -subj "$2" -out "$work/$1.csr" 2>/dev/null
  printf '%s\n' "$5" > "$work/$1.ext"
  openssl x509 -req -in "$work/$1.csr" -CA "$3.pem" -CAkey "$work/$3.key" -set_serial "$4" \
    -extfile "$work/$1.ext" ${6:-$long} -out "$work/$1.crt" 2>/dev/null
  cat "$work/$1.crt" "$work/$1.key" > "$1.pem"
}

ca ca "/CN=correxxt test CA" 0x10
ca clientca "/CN=correxxt test client CA" 0x11
leaf server "/CN=localhost" ca 0x8F00000000000001 "subjectAltName=DNS:localhost,IP:127.0.0.1,IP:::1
extendedKeyUsage=serverAuth"
leaf other "/CN=other.example" ca 0x02 "subjectAltName=DNS:other.example,DNS:*.wild.example
extendedKeyUsage=serverAuth"
leaf expired "/CN=localhost" ca 0x03 "subjectAltName=DNS:localhost
extendedKeyUsage=serverAuth" "-not_before 20200101000000Z -not_after 20210101000000Z"
leaf client "/C=AT/O=correxxt/OU=Tests/CN=correxxt test client" clientca 0x04 "subjectAltName=email:client@example.org
extendedKeyUsage=clientAuth"
leaf serverasclient "/CN=not a client" clientca 0x05 "extendedKeyUsage=serverAuth"

# Self-signed: one with a key of each kind PEM files hold.
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$work/self.key" -subj "/CN=someone" -set_serial 0x12 \
  -addext subjectAltName=DNS:localhost $long -out "$work/self.crt" 2>/dev/null
cat "$work/self.crt" "$work/self.key" > self.pem
openssl ecparam -name prime256v1 -genkey -noout -out "$work/ec.key"
openssl req -x509 -key "$work/ec.key" -subj "/CN=ec" -set_serial 0x13 -addext subjectAltName=DNS:localhost $long \
  -out "$work/ec.crt" 2>/dev/null
cat "$work/ec.crt" "$work/ec.key" > ec.pem
openssl rsa -in "$work/self.key" -traditional -out "$work/pkcs1.key" 2>/dev/null
cat "$work/self.crt" "$work/pkcs1.key" > pkcs1.pem
openssl pkcs8 -topk8 -in "$work/self.key" -passout pass:test -v2 aes-256-cbc -out "$work/enc.key"
cat "$work/self.crt" "$work/enc.key" > encrypted.pem
openssl rsa -in "$work/self.key" -aes128 -passout pass:test -traditional -out "$work/legacy.key" 2>/dev/null
cat "$work/self.crt" "$work/legacy.key" > legacyencrypted.pem

# A certificate that says it is not an authority (CA:FALSE), and one issued
# with its key: trusted, it issues nothing that is verified.
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$work/notca.key" -subj "/CN=correxxt test not a CA" \
  -set_serial 0x14 -addext basicConstraints=critical,CA:FALSE $long -out notca.pem 2>/dev/null
leaf notcaleaf "/CN=localhost" notca 0x15 "subjectAltName=DNS:localhost,IP:127.0.0.1
extendedKeyUsage=serverAuth"

# A certificate with another's key.
cat "$work/server.crt" "$work/other.key" > mismatch.pem

# Keystores: the server's with its CA, with the password "test"; one without a MAC;
# one with the empty password; one in PKCS#12's older encryption; one with no key.
openssl pkcs12 -export -in "$work/server.crt" -inkey "$work/server.key" -certfile ca.pem \
  -passout pass:test -out server.p12
openssl pkcs12 -export -in "$work/server.crt" -inkey "$work/server.key" -nomac \
  -passout pass:test -out nomac.p12
openssl pkcs12 -export -in "$work/server.crt" -inkey "$work/server.key" -passout pass: -out empty.p12
openssl pkcs12 -export -in "$work/server.crt" -inkey "$work/server.key" -legacy \
  -passout pass:test -out legacy.p12 2>/dev/null
openssl pkcs12 -export -in "$work/server.crt" -nokeys -passout pass:test -out nokey.p12
# A keystore whose key derivations take more iterations than a read takes.
openssl pkcs12 -export -in "$work/server.crt" -inkey "$work/server.key" -iter 10000001 \
  -passout pass:test -out costly.p12

openssl x509 -in ca.pem -outform der -out ca.der
