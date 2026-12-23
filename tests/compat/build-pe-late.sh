#!/bin/sh
# SPDX-License-Identifier: MIT
# Requires Wine's widl (or WIDL=/path/to/widl). Copy both programs to C:\Setup
# on a disposable WXE guest and run late64.exe. Expect exit 0.
set -eu
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
"${WIDL:-widl}" -m32 -t -o "$out/late.tlb" "$src/windows_late.idl"
echo "1 TYPELIB \"$out/late.tlb\"" >"$work/late.rc"
llvm-rc /fo "$work/late.res" "$work/late.rc"
for bits in 32 64; do
    if [ "$bits" = 32 ]; then
        target=i686; machine=i386; arch=x86
        def kernel32 ExitProcess@4 GetCommandLineW@0 GetModuleFileNameW@12
        def ole32 CoInitializeEx@8 CoUninitialize@0 GetRunningObjectTable@8 CreateItemMoniker@12
        def oleaut32 LoadTypeLib@8 SysAllocString@4 SysFreeString@4
    else
        target=x86_64; machine=i386:x86-64; arch=x64
        def kernel32 ExitProcess GetModuleFileNameW CreateProcessW WaitForSingleObject GetExitCodeProcess
        def ole32 CoInitializeEx CoUninitialize GetRunningObjectTable CreateItemMoniker
        def oleaut32 LoadTypeLib SysAllocString SysFreeString
        def user32 PeekMessageW DispatchMessageW
    fi
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -c "$src/windows_late.c" -o "$work/late.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/late$bits.exe" "$work/late.obj" "$work/late.res" "$work"/*.lib
done
