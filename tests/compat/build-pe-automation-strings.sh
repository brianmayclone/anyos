#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-automation-strings.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat >"$work/oleaut32.def" <<'DEF'
LIBRARY oleaut32.dll
EXPORTS
SysAllocString @2 NONAME
SysFreeString @6 NONAME
SysStringLen @7 NONAME
SafeArrayDestroy @16 NONAME
SafeArrayGetElement @25 NONAME
SafeArrayPutElement @26 NONAME
SafeArrayAllocDescriptor @36 NONAME
SafeArrayAllocData @37 NONAME
SafeArrayDestroyDescriptor @38 NONAME
VarI2FromStr @54 NONAME
VarI4FromR8 @61 NONAME
VarI4FromStr @64 NONAME
VarR4FromStr @74 NONAME
VarCyFromStr @104 NONAME
VarBstrFromI2 @109 NONAME
VarBstrFromCy @113 NONAME
LHashValOfNameSys @165 NONAME
LHashValOfNameSysA @166 NONAME
OaBuildVersion @170 NONAME
VarI8FromStr @339 NONAME
VarBstrFromI8 @368 NONAME
DEF
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS ExitProcess >"$work/kernel32.def"
for dll in kernel32 oleaut32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_automation_strings.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work/kernel32.lib" "$work/oleaut32.lib"
