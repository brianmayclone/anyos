#!/usr/bin/env bash
# Build the Win64 window placement probe without a Windows SDK.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        printf ' %s\n' "$@"
    } > "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
options=()
if [[ ${2:-} == --open || ${2:-} == --save ]]; then
    if [[ $2 == --save ]]; then options+=(-DTEST_SAVE); else options+=(-DTEST_OPEN); fi
    imports ole32 CoInitializeEx CoUninitialize CoCreateInstance CoTaskMemFree CreateBindCtx
fi
imports kernel32 GetModuleHandleA ExitProcess GetFullPathNameW CreateFileW ReadFile CloseHandle
imports user32 GetWindowPlacement SetWindowPlacement CreateDialogIndirectParamW DestroyWindow
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror "${options[@]}" -c "$(dirname "$0")/windows_placement.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/test.obj" "$work"/*.lib
