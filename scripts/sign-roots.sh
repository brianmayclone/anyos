#!/usr/bin/env bash
# Sign the list of trusted authorities for the assets of the latest release:
# sign-roots.sh DIRECTORY. Update the list first, see libs/libtls/examples/roots.rs.
set -euo pipefail
umask 077
ulimit -c 0
root=$(cd "$(dirname "$0")/.." && pwd)
keydir="${XDG_DATA_HOME:-$HOME/.local/share}/anyos/signing"
pub="$keydir/anyos-release.pub.pem"
list="$root/sysroot/System/etc/ssl/roots.bin"
cd "${1:?Supply the release directory}"
[[ $(head -1 "$list") == "anyOS roots 1" && ! -e anyos-roots.sig ]]
openssl rsa -pubin -in "$pub" -noout -modulus | cut -d= -f2 | xxd -r -p |
    cmp - "$root/bin/sysupdate/src/release-next.modulus"
install -m 644 "$list" anyos-roots.bin
systemd-creds decrypt --user --name=anyos-release "$keydir/anyos-release.cred" - |
    openssl dgst -sha256 -sign /dev/stdin -out anyos-roots.sig anyos-roots.bin
openssl dgst -sha256 -verify "$pub" -signature anyos-roots.sig anyos-roots.bin
sha256sum anyos-roots.bin anyos-roots.sig >> SHA256SUMS
