#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-copyfile.sh OUT64 OUT32
set -euo pipefail
out64=${1:?output PE32+}
out32=${2:?output PE32}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat >"$work/kernel32.def" <<'DEF'
LIBRARY kernel32.dll
EXPORTS
 ExitProcess@4
 GetLastError@0
 GetModuleHandleA@4
 GetProcAddress@8
 CloseHandle@4
 FindClose@4
 GetTempPathW@8
 GetTempFileNameW@16
 CreateFileW@28
 WriteFile@20
 ReadFile@20
 DeleteFileW@4
 CopyFileW@12
 CreateDirectoryW@8
 RemoveDirectoryW@4
DEF
sed -E 's/@[0-9]+$//' "$work/kernel32.def" >"$work/kernel64.def"
build_copyfile() {
    llvm-dlltool -m "$2" -k -d "$work/kernel$3.def" -l "$work/kernel.lib"
    clang --target="$1-pc-windows-msvc" -Os -fno-inline-functions -ffreestanding \
        -fno-stack-protector -Wall -Wextra -Werror -c "$(dirname "$0")/windows_copyfile.c" \
        -o "$work/test.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        "/out:$4" "$work/test.obj" "$work/kernel.lib"
}
build_copyfile x86_64 i386:x86-64 64 "$out64"
build_copyfile i686 i386 32 "$out32"
