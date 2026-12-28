#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-unread-output.sh OUT64 OUT32
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # target machine linker-machine out
    { echo "LIBRARY kernel32.dll"; echo EXPORTS
      for name in GetStdHandle@4 WriteFile@20 GetLastError@0 ExitProcess@4; do [ "$2" = i386 ] && echo "$name" || echo "${name%@*}"; done; } >"$work/k.def"
    llvm-dlltool -m "$2" -k -d "$work/k.def" -l "$work/k.lib"
    clang --target="$1" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_unread_output.c" -o "$work/test.obj"
    lld-link /machine:"$3" /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$4" "$work/test.obj" "$work/k.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 "$1"
build i686-pc-windows-msvc i386 x86 "$2"
