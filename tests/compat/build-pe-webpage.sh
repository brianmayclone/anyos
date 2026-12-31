#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess Sleep OutputDebugStringA GetCommandLineW LoadLibraryW GetProcAddress
library ole32 CoInitialize CoUninitialize CoCreateInstance CoTaskMemFree
library oleaut32 SysAllocString SysFreeString SafeArrayCreateVector SafeArrayPutElement SafeArrayDestroy
library user32 PeekMessageW DispatchMessageW TranslateMessage RegisterClassExW CreateWindowExW DefWindowProcW GetClientRect
flag=
case "${2:-webpage}" in
    isolated) source=windows_webpage.c; flag=-DLOCAL_FORWARD ;;
    policy) source=windows_webview2_policy.c; library advapi32 RegCreateKeyExW RegSetValueExW RegCloseKey ;;
    webpage|webview2) source="windows_${2:-webpage}.c" ;;
    *) exit 2 ;;
esac
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector \
    -Wall -Wextra -Werror $flag -c "$(dirname "$0")/$source" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/test.obj" "$work/"*.lib
