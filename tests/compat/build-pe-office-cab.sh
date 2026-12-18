#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/kernel.def" <<'DEF'
LIBRARY KERNEL32.dll
EXPORTS
 GetProcessHeap@0
 HeapAlloc@12
 HeapFree@12
 CreateFileW@28
 ReadFile@20
 CloseHandle@4
 SetFilePointer@16
DEF
llvm-dlltool -m i386 -k -d "$tmp/kernel.def" -l "$tmp/kernel.lib"
printf 'LIBRARY CABINET.dll\nEXPORTS\n FDICreate @20 NONAME\n FDICopy @22 NONAME\n FDIDestroy @23 NONAME\n' > "$tmp/cab.def"
llvm-dlltool -m i386 -d "$tmp/cab.def" -l "$tmp/cab.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_office_cab.c" -o "$tmp/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"${1:-checkcab.exe}" \
    "$tmp/probe.obj" "$tmp/kernel.lib" "$tmp/cab.lib"
