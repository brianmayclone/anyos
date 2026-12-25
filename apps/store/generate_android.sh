#!/bin/sh
# Renew android.tsv and android-icons.tsv, which the App Store shows until the
# first own catalog is there. Run it before a release. Every catalog is checked
# against the signature of its source.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
set --
for key in $(sed -n 's/^ *key: "\(.*\)",/\1/p' "$root/libs/libaxe/src/source.rs"); do
    base=$(sed -n "/key: \"$key\"/,/signer:/s/^ *base: \"\(.*\)\",/\1/p" "$root/libs/libaxe/src/source.rs")
    curl -fsS --retry 2 -o "$folder/$key.jar" "$base/entry.jar"
    curl -fsS --retry 2 -o "$folder/$key.json" "$base/index-v2.json"
    set -- "$@" "$key" "$folder/$key.jar" "$folder/$key.json"
done
sh "$root/tests/axe/test_fdroid.sh" --rows "$root/apps/store" "$@"
