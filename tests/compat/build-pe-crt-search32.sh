#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:?PE32 output}
flags=()
imports=()
case ${2:-} in
    '') ;;
    times)
        flags=(-DCHECK_TIMES)
        imports=(CreateFileW@28 SetFileTime@16 CloseHandle@4 FindFirstFileW@8 FindClose@4) ;;
    *) exit 2 ;;
esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryW@4 GetProcAddress@8 \
    GetLastError@0 SetLastError@4 ExitProcess@4 "${imports[@]}" >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    "${flags[@]}" -c "$(dirname "$0")/windows_crt_search32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/k.lib"
