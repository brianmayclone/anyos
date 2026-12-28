#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-handle-listing.sh OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS ExitProcess GetLastError CreateFileW WriteFile CloseHandle CreatePipe \
    CreateDirectoryW RemoveDirectoryW DeleteFileW GetFileInformationByHandleEx GetVolumeInformationByHandleW \
    GetVolumeInformationW >"$tmp/k.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/k.def" -l "$tmp/k.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_handle_listing.c" -o "$tmp/test.obj"
lld-link /machine:x64 /nodefaultlib /subsystem:console /entry:start /out:"$1" "$tmp/test.obj" "$tmp/k.lib"
