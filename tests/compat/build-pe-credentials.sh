#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-credentials.sh PE32+.exe [PE32.exe]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=$(dirname "$0")/windows_credentials.c
# Name and size of the arguments on the stack of a PE32 program.
library() { # machine dll name:bytes...
    local item
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$2"
        for item in "${@:3}"; do
            if [ "$1" = i386 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
        done
    } >"$work/$2.def"
    llvm-dlltool -m "$1" -k -d "$work/$2.def" -l "$work/$2.lib"
}
build() { # target, machine of the import library, of the linker, output
    library "$2" kernel32 ExitProcess:4 GetLastError:0 GetCommandLineW:0 LocalFree:4 CreateFileW:28 ReadFile:20 WriteFile:20 CloseHandle:4
    library "$2" advapi32 CredWriteW:8 CredReadW:16 CredDeleteW:12 CredEnumerateW:16 CredFree:4
    library "$2" crypt32 CryptProtectData:28 CryptUnprotectData:28
    clang --target="$1" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$src" -o "$work/test.obj"
    lld-link /machine:"$3" /nodefaultlib /safeseh:no /entry:start /subsystem:console /timestamp:0 \
        /out:"$4" "$work/test.obj" "$work"/*.lib
}
build x86_64-pc-windows-msvc i386:x86-64 x64 "$1"
if [ $# -gt 1 ]; then build i686-pc-windows-msvc i386 x86 "$2"; fi
