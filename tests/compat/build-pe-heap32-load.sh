#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-heap32-load.sh OUT.exe [OUT-NOT-NXCOMPAT.exe]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetProcessHeap@0 HeapCreate@12 HeapDestroy@4 HeapAlloc@12 HeapFree@12 \
    HeapValidate@12 HeapWalk@8 CreateThread@24 WaitForSingleObject@8 Sleep@4 QueryPerformanceCounter@4 \
    QueryPerformanceFrequency@4 VirtualQuery@12 GetCommandLineA@0 GetExitCodeThread@8 GetStdHandle@4 WriteFile@20 ExitProcess@4 >"$work/k.def"
llvm-dlltool -m i386 -k -d "$work/k.def" -l "$work/k.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_heap32_load.c" -o "$work/t.obj"
link() { lld-link /machine:x86 /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "$@" "$work/t.obj" "$work/k.lib"; }
link /out:"$1"
[ $# -lt 2 ] || link /nxcompat:no /out:"$2"
