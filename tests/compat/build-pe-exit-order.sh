#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-exit-order.sh FOLDER : exit32.exe with exitorder.dll
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=$(dirname "$0")/windows_exit_order.c
printf 'LIBRARY kernel32.dll\nEXPORTS\n Sleep@4\n TlsAlloc@0\n TlsFree@4\n TlsSetValue@8\n TlsGetValue@4\n WaitForSingleObject@8\n TerminateProcess@8\n GetCurrentProcess@0\n ExitProcess@4\n CreateThread@24\n' >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
cc=(clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -Wall -Wextra -Werror -c "$src")
link=(lld-link /machine:x86 /safeseh:no /nodefaultlib /timestamp:0 "$work/k.lib")
"${cc[@]}" -DDLL -o "$work/dll.obj"
"${cc[@]}" -o "$work/exe.obj"
"${link[@]}" /dll /entry:DllMain /out:"$1/exitorder.dll" /implib:"$work/order.lib" "$work/dll.obj"
"${link[@]}" /entry:mainCRTStartup /subsystem:console /out:"$1/exit32.exe" "$work/exe.obj" "$work/order.lib"
