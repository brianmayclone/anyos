#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
root="$tmp/old checkout"
git init -q "$root"
cp "$repo/cleanup_repository.sh" "$root/"
cd "$root"
mkdir -p cmake kernel apps/aslmanager/target bin/aslctl/target system/daemons/asld/target \
    build/sysroot/{System/{bin,firmware/avm,var/asl},Applications} build/user-target
touch Cargo.toml cmake/UserPrograms.cmake apps/aslmanager/local.txt \
    bin/aslctl/target/file build/sysroot/System/bin/{asld,avm} \
    build/sysroot/System/firmware/avm/seabios.bin build/sysroot/System/var/asl/user.raw \
    build/sysroot/.stamp build/user-target/.workspace-stamp build/anyos.img
mkdir 'build/sysroot/Applications/ASL Manager.app'
touch system/daemons/asld/Cargo.toml
# A symlink in the middle must abort before moving any earlier items.
ln -s "$tmp" build/sysroot/System/etc
if ./cleanup_repository.sh; then exit 1; fi
test -f bin/aslctl/target/file
unlink build/sysroot/System/etc
git add -f build/sysroot/System/bin/asld
if ./cleanup_repository.sh; then exit 1; fi
test -f bin/aslctl/target/file
git rm --cached -q build/sysroot/System/bin/asld
cd "$tmp"
"$root/cleanup_repository.sh" --dry-run
test -f "$root/build/sysroot/.stamp"
test ! -e "$root/build/cleanup"
"$root/cleanup_repository.sh"
"$root/cleanup_repository.sh"
cd "$root"
backups=(build/cleanup.*)
test "${#backups[@]}" = 1
for path in bin/aslctl/target/file build/sysroot/System/bin/asld \
    'build/sysroot/Applications/ASL Manager.app' build/sysroot/.stamp build/user-target/.workspace-stamp; do
    test ! -e "$path"
    test -e "${backups[0]}/$path"
done
for path in apps/aslmanager/local.txt system/daemons/asld/target build/sysroot/System/bin/avm \
    build/sysroot/System/firmware/avm/seabios.bin build/sysroot/System/var/asl/user.raw build/anyos.img; do
    test -e "$path"
done
echo 'Repository cleanup checks passed'
