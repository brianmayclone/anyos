#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-input-context.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    printf '%s\n' "LIBRARY $1.dll" EXPORTS "${@:2}" >"$work/$1.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$1.def" -l "$work/$1.lib"
}
imports imm32 ImmAssociateContext ImmAssociateContextEx ImmCreateContext ImmDestroyContext ImmGetCandidateWindow ImmGetCompositionFontW ImmGetCompositionStringW ImmGetCompositionWindow ImmGetContext ImmGetConversionStatus ImmGetOpenStatus ImmNotifyIME ImmReleaseContext ImmSetCandidateWindow ImmSetCompositionFontA ImmSetCompositionWindow ImmSetConversionStatus ImmSetOpenStatus
imports user32 CreateWindowExW DestroyWindow
imports kernel32 GetLastError ExitProcess
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_input_context.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work/kernel32.lib" "$work/user32.lib" "$work/imm32.lib"
