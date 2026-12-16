#!/bin/sh
# SPDX-License-Identifier: MIT
# Run only in a new private test directory. Nothing is installed or trusted.
set -eu
umask 077
here=$(dirname "$0")
cc -O2 -Wall -Wextra -Werror -std=c11 "$here/peer.c" -lssl -lcrypto -o peer
for ca in ca unrelated; do
    openssl req -x509 -newkey rsa:2048 -nodes -days 2 -sha256 -subj "/CN=Temporary $ca" \
        -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign,cRLSign \
        -keyout "$ca.key" -out "$ca.pem"
    openssl x509 -in "$ca.pem" -outform DER -out "$ca.der"
done
leaf() {
    name="$1"
    shift
    openssl req -new -nodes -subj "/CN=$name.test" -keyout "$name.key" -out "$name.csr" "$@"
    {
        echo basicConstraints=critical,CA:FALSE
        echo keyUsage=critical,digitalSignature
        if [ "$name" = server ]; then
            echo extendedKeyUsage=serverAuth
            echo subjectAltName=DNS:radius.test
        else
            echo extendedKeyUsage=clientAuth
        fi
    } > "$name.ext"
    openssl x509 -req -in "$name.csr" -CA ca.pem -CAkey ca.key -CAcreateserial \
        -days 2 -sha256 -extfile "$name.ext" -out "$name.pem"
    openssl x509 -in "$name.pem" -outform DER -out "$name.der"
    openssl pkcs8 -topk8 -nocrypt -in "$name.key" -outform DER -out "$name.pk8"
}
leaf server -newkey rsa:2048
leaf rsa -newkey rsa:2048
leaf ec -newkey ec -pkeyopt ec_paramgen_curve:prime256v1
