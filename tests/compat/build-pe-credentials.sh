#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-credentials.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.lib"
}
imports kernel32 ExitProcess GetLastError GetCommandLineW LocalFree CreateFileW ReadFile WriteFile CloseHandle
imports advapi32 CredWriteW CredReadW CredDeleteW CredEnumerateW CredFree
imports crypt32 CryptProtectData CryptUnprotectData
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_credentials.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work"/{kernel32,advapi32,crypt32}.lib
