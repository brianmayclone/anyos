#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
for bits in 32 64; do
    if [ "$bits" = 32 ]; then
        target=i686; machine=i386; arch=x86
        def kernel32 ExitProcess@4 GetCommandLineW@0
        def ole32 CoInitializeEx@8 CoUninitialize@0 GetRunningObjectTable@8 CreateItemMoniker@12
    else
        target=x86_64; machine=i386:x86-64; arch=x64
        def kernel32 ExitProcess CreateProcessW GetCurrentThreadId GetTickCount WaitForSingleObject GetExitCodeProcess CloseHandle
        def ole32 CoInitializeEx CoUninitialize GetRunningObjectTable CreateItemMoniker CreateClassMoniker
        def user32 PeekMessageW TranslateMessage DispatchMessageW
    fi
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_rot64.c" -o "$work/rot.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/rot$bits.exe" "$work/rot.obj" "$work"/*.lib
done
