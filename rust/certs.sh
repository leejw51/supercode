#!/bin/bash
# Run once on a trusted machine using OpenSSL 3. Optional SAN, e.g. IP:192.168.1.10
set -euo pipefail
umask 077
dir=${SUPERCODE_TLS:-"$HOME/.supercode/tls"}
mkdir -p "$(dirname "$dir")"
mkdir "$dir"
cd "$dir"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 365 \
  -subj /CN=Supercode-CA -addext basicConstraints=critical,CA:TRUE \
  -addext keyUsage=critical,keyCertSign,cRLSign -keyout ca.key -out ca.pem
for name in server client; do
  openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
    -subj "/CN=supercode-$name" -keyout "$name.key" -out "$name.csr"
  {
    echo basicConstraints=critical,CA:FALSE
    echo keyUsage=critical,digitalSignature
    echo extendedKeyUsage="${name}Auth"
    if [[ $name == server ]]; then
      echo "subjectAltName=DNS:localhost,IP:127.0.0.1${1:+,$1}"
    fi
  } > "$name.ext"
  openssl x509 -req -in "$name.csr" -CA ca.pem -CAkey ca.key -CAcreateserial \
    -days 180 -extfile "$name.ext" -out "$name.pem"
done
