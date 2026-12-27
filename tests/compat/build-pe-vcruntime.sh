#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-vcruntime.sh OUT.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 WaitForSingleObject@8 Sleep@4 \
    GetModuleHandleA@4 GetProcAddress@8 >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fshort-wchar -Wall -Wextra -Werror \
    -Wno-unused-function -c "$(dirname "$0")/windows_vcruntime.c" -o "$work/t.obj"
lld-link /machine:x86 /nodefaultlib /safeseh:no /entry:start /subsystem:console /out:"$1" "$work/t.obj" "$work/k.lib"
