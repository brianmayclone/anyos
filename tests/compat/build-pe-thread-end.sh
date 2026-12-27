#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-thread-end.sh DIRECTORY: end32.exe, end64.exe and the
# libraries end32.dll and end64.dll, which belong into the root of drive C
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
names='CreateThread@24 CreateEventW@16 SetEvent@4 WaitForSingleObject@8 CloseHandle@4 ExitThread@4
    FreeLibraryAndExitThread@8 ExitProcess@4 GetExitCodeThread@8 LoadLibraryW@4 GetProcAddress@8'
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 list=$names dll='State=_State@0'; else
        machine=i386:x86-64 target=x86_64 link=x64 list=$(sed 's/@[0-9]*//g' <<<"$names") dll=State; fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $list >"$tmp/k.def"
    llvm-dlltool -m $machine -k -d "$tmp/k.def" -l "$tmp/k.lib"
    for part in LIBRARY PROGRAM; do
        clang --target=$target-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -fshort-wchar -Wall -Wextra -Werror \
            -D$part "-DNAME=L\"C:\\\\end$bits.dll\"" -c "$(dirname "$0")/windows_thread_end.c" -o "$tmp/$part.obj"
    done
    entry=DllMain; [[ $bits == 32 ]] && entry=DllMain@12
    lld-link /machine:$link /nodefaultlib /dll /entry:$entry /export:$dll /out:"$1/end$bits.dll" \
        /implib:"$tmp/dll.lib" "$tmp/LIBRARY.obj" "$tmp/k.lib"
    lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/end$bits.exe" \
        "$tmp/PROGRAM.obj" "$tmp/k.lib"
done
