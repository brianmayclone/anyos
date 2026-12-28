#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-input-forms.sh OUT32
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # name exports...
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386 -k -d "$work/$1.def" -l "$work/$1.lib"
}
library imm32 ImmGetContext@4 ImmReleaseContext@8 ImmAssociateContextEx@12 ImmGetCompositionWindow@8 ImmSetCompositionWindow@8 \
    ImmGetCandidateWindow@12 ImmSetCandidateWindow@8 ImmGetCompositionFontW@8 ImmSetCompositionFontA@8 \
    ImmSetCompositionStringW@24
library user32 CreateWindowExW@48
library kernel32 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 GetLastError@0 SetLastError@4 ExitProcess@4
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_input_forms.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$1" \
    "$work/test.obj" "$work/imm32.lib" "$work/user32.lib" "$work/kernel32.lib"
