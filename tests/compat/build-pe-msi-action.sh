#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Output the PE64 probe and its own MSI in a caller-supplied directory.
set -euo pipefail
mkdir -p "$1"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
bash "$src/build-pe-msi-database.sh" "$out/action.exe" --action
cd "$work"
printf '%s\n' 'LIBRARY msi.dll' EXPORTS 'MsiSetPropertyW @145 NONAME' > msi.def
llvm-dlltool -m i386:x86-64 -d msi.def -l msi.lib
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$src/windows_msi_action_dll.c" -o probe.obj
lld-link /machine:x64 /nodefaultlib /dll /noentry /out:probe.dll probe.obj msi.lib
cp "$src/windows_msi_action.wxs" probe.wxs
wixl -a x64 -o "$out/probe.msi" probe.wxs
