#!/usr/bin/env bash
# Build the reviewed catalog in a private directory. Only an explicit sign
# after a byte-for-byte rebuild can access the local release credential.
set -euo pipefail
umask 077
ulimit -c 0
root=$(cd "$(dirname "$0")/.." && pwd)
if [[ $# != 3 || ! $1 =~ ^(build|check|sign)$ ]]; then
    echo "usage: $0 build|check|sign VERSION DIRECTORY" >&2
    exit 2
fi
action=$1
version=$2
dest=$3
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
build="$work/modules"
catalog="$work/catalog"

# Explicit allowlist. Never glob example or developer bundles into a release.
bash "$root/drivers/serial/pci16550/build.sh" "$build" "$version"
python3 "$root/scripts/pack_drivers.py" "$version" "$catalog" \
    "$build"/PCI16550-1b36-{0002,0003,0004}.ddv
index=anyos-x86_64.drivers
(cd "$catalog" && sha256sum "$index" anyos-x86_64.*.ddv)

if [[ $action == build ]]; then
    mkdir -- "$dest"
    cp -- "$catalog"/* "$dest/"
    exit
fi
[[ -d $dest && ! -L $dest ]]
# This is an unsigned release candidate. Reject stale or extra files and
# symlinks before accepting it for signing.
[[ -z $(find "$dest" -mindepth 1 ! -type f -print -quit) ]]
diff -qr -- "$catalog" "$dest"
if [[ $action == check ]]; then
    echo "Verified unsigned anyOS driver catalog for $version"
    exit
fi

keydir="${XDG_DATA_HOME:-$HOME/.local/share}/anyos/signing"
pub="$keydir/anyos-release.pub.pem"
openssl rsa -pubin -in "$pub" -noout -modulus | cut -d= -f2 | xxd -r -p |
    cmp - "$root/bin/sysupdate/src/release-next.modulus"
# Sign the private, rebuilt copy. No unreviewed destination file is signed.
systemd-creds decrypt --user --name=anyos-release "$keydir/anyos-release.cred" - |
    openssl dgst -sha256 -sign /dev/stdin -out "$work/signature" "$catalog/$index"
openssl dgst -sha256 -verify "$pub" -signature "$work/signature" "$catalog/$index"
diff -qr -- "$catalog" "$dest"
# Use exclusive creation on the destination filesystem. Never replace a signature.
python3 - "$work/signature" "$dest/$index.sig" <<'PY'
from pathlib import Path
import sys
sig = Path(sys.argv[1]).read_bytes()
if len(sig) != 384:
    sys.exit("Unexpected signature length")
with Path(sys.argv[2]).open("xb") as f:
    f.write(sig)
PY
