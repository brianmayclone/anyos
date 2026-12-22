#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:?expected output EXE path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 LoadLibraryA@4 GetModuleHandleW@4 GetProcAddress@8 FreeLibrary@4 GetLastError@0 >"$work/kernel32.def"
cat >"$work/oleaut32.def" <<'DEF'
LIBRARY oleaut32.dll
EXPORTS
SysReAllocStringLen@12 @5 NONAME
SysFreeString@4 @6 NONAME
SysStringLen@4 @7 NONAME
SafeArrayCreate@12 @15 NONAME
SafeArrayDestroy@4 @16 NONAME
SafeArrayGetDim@4 @17 NONAME
SafeArrayGetUBound@12 @19 NONAME
SafeArrayGetLBound@12 @20 NONAME
SafeArrayGetElement@12 @25 NONAME
SafeArrayPutElement@12 @26 NONAME
SafeArrayCopy@8 @27 NONAME
DEF
for dll in kernel32 oleaut32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_safearray32.c" -o "$work/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/probe.obj" "$work/kernel32.lib" "$work/oleaut32.lib"
# Check the linked image too. A named import could mask a broken ordinal.
llvm-readobj --coff-imports "$out" | awk '
    $1 == "Format:" { pe32 = ($2 == "COFF-i386") }
    $1 == "Name:" { ole = (tolower($2) == "oleaut32.dll") }
    ole && $1 == "Symbol:" {
        if (NF != 2 || $2 !~ /^\([0-9]+\)$/) exit 1
        ++seen[substr($2, 2, length($2) - 2)]
        ++count
    }
    END {
        n = split("5 6 7 15 16 17 19 20 25 26 27", ids)
        if (!pe32 || count != n) exit 1
        for (i = 1; i <= n; ++i) if (seen[ids[i]] != 1) exit 1
    }
' || { echo "unexpected PE32 OLEAUT32 imports" >&2; exit 1; }
