#!/usr/bin/env bash
# Sign a reviewed local release. Only the detached signature leaves this host.
set -euo pipefail
umask 077
ulimit -c 0
root=$(cd "$(dirname "$0")/.." && pwd)
keydir="${XDG_DATA_HOME:-$HOME/.local/share}/anyos/signing"
pub="$keydir/anyos-release.pub.pem"
cd "${1:?Supply the extracted release directory}"
sha256sum --check SHA256SUMS
manifest=anyos-x86_64.manifest
sig=anyos-x86_64.sig
[[ -s $manifest && -s anyos-x86_64.payload && ! -e $sig && ! -L $sig ]]
[[ $(head -1 "$manifest" | cut -f4) == "$(stat -c %s anyos-x86_64.payload)" ]]
openssl rsa -pubin -in "$pub" -noout -modulus | cut -d= -f2 | xxd -r -p |
    cmp - "$root/bin/sysupdate/src/release-next.modulus"
tmp=$(mktemp "./.signature.XXXXXXXX")
trap 'rm -f "$tmp"' EXIT
systemd-creds decrypt --user --name=anyos-release "$keydir/anyos-release.cred" - |
    openssl dgst -sha256 -sign /dev/stdin -out "$tmp" "$manifest"
openssl dgst -sha256 -verify "$pub" -signature "$tmp" "$manifest"
ln "$tmp" "$sig"
sha256sum "$sig" >> SHA256SUMS
