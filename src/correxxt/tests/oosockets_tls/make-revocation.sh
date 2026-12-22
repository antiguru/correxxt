#!/bin/sh
# Makes the authority, certificates and revocation lists the tests of
# TLSOptions~revocationList read. Run from this directory; it overwrites
# them. The keys are for these tests only.
set -eu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
long="-not_before 20260101000000Z -not_after 21260101000000Z"

openssl req -x509 -newkey rsa:2048 -nodes -keyout "$work/revca.key" -subj "/CN=correxxt test revoking CA" \
  -set_serial 0x20 -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign,cRLSign \
  $long -out revca.pem 2>/dev/null

leaf() { # name subject serial extensions
  openssl req -newkey rsa:2048 -nodes -keyout "$work/$1.key" -subj "$2" -out "$work/$1.csr" 2>/dev/null
  printf '%s\n' "$4" > "$work/$1.ext"
  openssl x509 -req -in "$work/$1.csr" -CA revca.pem -CAkey "$work/revca.key" -set_serial "$3" \
    -extfile "$work/$1.ext" $long -out "$work/$1.crt" 2>/dev/null
  cat "$work/$1.crt" "$work/$1.key" > "$1.pem"
}
server="subjectAltName=DNS:localhost,IP:127.0.0.1
extendedKeyUsage=serverAuth"
client="extendedKeyUsage=clientAuth"
leaf revoked "/CN=localhost" 0x21 "$server"
leaf unrevoked "/CN=localhost" 0x22 "$server"
leaf revokedclient "/CN=correxxt revoked client" 0x23 "$client"
leaf unrevokedclient "/CN=correxxt unrevoked client" 0x24 "$client"

# The authority's list, which revokes revoked.pem and revokedclient.pem,
# and a delta list of it, which no verifier takes.
cat > "$work/ca.cnf" <<CNF
[ca]
default_ca = test
[test]
database = $work/index.txt
crlnumber = $work/crlnumber
default_md = sha256
default_crl_days = 36500
crl_extensions = crl
[crl]
authorityKeyIdentifier = keyid:always
CNF
: > "$work/index.txt"
echo 01 > "$work/crlnumber"
gencrl() { # file [options]
  file=$1; shift
  openssl ca -config "$work/ca.cnf" -cert revca.pem -keyfile "$work/revca.key" -gencrl "$@" -out "$file" 2>/dev/null
}
gencrl "$work/before.crl" -crl_lastupdate 20260101000000Z
for name in revoked revokedclient; do
  openssl ca -config "$work/ca.cnf" -cert revca.pem -keyfile "$work/revca.key" \
    -revoke "$work/$name.crt" -crl_reason keyCompromise 2>/dev/null
done
gencrl revca.crl
openssl crl -in "$work/before.crl" -gendelta revca.crl -key "$work/revca.key" -out revdelta.crl
openssl crl -in revca.crl -outform der -out revca.der.crl
# The list with the last byte of its signature changed, which its issuer's
# key does not verify.
last=$(tail -c 1 revca.der.crl | od -An -tu1 | tr -d ' ')
if [ "$last" = 0 ]; then byte='\001'; else byte='\000'; fi
{ head -c -1 revca.der.crl; printf "$byte"; } > revbadsig.der.crl
