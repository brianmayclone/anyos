#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Install both files together in the guest. The EXE should return zero.
set -euo pipefail
out=${1:?output directory required}
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess LoadLibraryA GetLastError GetFileAttributesA GetModuleFileNameA >"$tmp/kernel.def"
printf '%s\n' 'LIBRARY NcRyPt.dll' EXPORTS NCryptMissingTestOperation >"$tmp/missing.def"
for dll in kernel missing; do
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
done
compile=(clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -x c -c -)
"${compile[@]}" -o "$tmp/dll.obj" <<'C'
__declspec(dllimport) unsigned NCryptMissingTestOperation(void);
int attach(void *base, unsigned reason, void *reserved) {
    return reason != 1 || NCryptMissingTestOperation() == 0;
}
C
lld-link /dll /nodefaultlib /entry:attach /base:0x295000000 /out:"$out/keycheck.dll" "$tmp/dll.obj" "$tmp/missing.lib"
"${compile[@]}" -o "$tmp/main.obj" <<'C'
#include <stdint.h>
__declspec(dllimport) void ExitProcess(unsigned);
__declspec(dllimport) unsigned GetLastError(void);
__declspec(dllimport) unsigned GetModuleFileNameA(uintptr_t, char *, unsigned);
__declspec(dllimport) unsigned GetFileAttributesA(const char *);
__declspec(dllimport) uintptr_t LoadLibraryA(const char *);
void entry(void) {
    char path[512];
    unsigned n = GetModuleFileNameA(0, path, sizeof path);
    if (!n || n >= sizeof path || !LoadLibraryA("ncrypt.dll")) ExitProcess(1);
    while (n && path[n-1] != '/' && path[n-1] != '\\') --n;
    if (!n || n + sizeof "keycheck.dll" > sizeof path) ExitProcess(3);
    for (unsigned i = 0; i < sizeof "keycheck.dll"; ++i) path[n+i] = "keycheck.dll"[i];
    if (GetFileAttributesA(path) == ~0u)
        ExitProcess(4);
    if (LoadLibraryA("keycheck.dll") || GetLastError() != 126)
        ExitProcess(2);
    ExitProcess(0);
}
C
lld-link /entry:entry /subsystem:console /nodefaultlib /out:"$out/keycheck.exe" "$tmp/main.obj" "$tmp/kernel.lib"
