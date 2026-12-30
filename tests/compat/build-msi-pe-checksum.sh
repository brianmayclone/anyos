#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Create three offline fixtures for wxe msi /verify. Only bad.msi should fail.
set -euo pipefail
out=${1:?usage: build-msi-pe-checksum.sh OUTPUT_DIRECTORY}
mkdir -p "$out"
out=$(realpath "$out")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$(dirname "$0")/windows_msi_payload.wxs" "$work/demo.wxs"
cd "$work"
printf 'void start(void) {}\n' | clang --target=x86_64-pc-windows-msvc -ffreestanding -c -x c - -o test.obj
lld-link /nodefaultlib /entry:start /subsystem:console /release /timestamp:0 /out:hello.txt test.obj
printf 'second\n' >second.txt
wixl -o good.msi demo.wxs
# Repackage after a one-byte change to the PE section padding. The cabinet
# checksum and MSI file hash will agree with the changed file in both controls.
printf '\001' | dd of=hello.txt bs=1 seek=$(($(stat -c %s hello.txt) - 1)) conv=notrunc status=none
wixl -o plain.msi demo.wxs
cp plain.msi bad.msi
for file in good.msi bad.msi plain.msi; do
    flags=17408
    if [[ $file == plain.msi ]]; then flags=16384; fi
    msibuild "$file" -q "UPDATE \`File\` SET \`Attributes\` = $flags WHERE \`File\` = 'Hello'"
done
cp good.msi plain.msi bad.msi "$out/"
