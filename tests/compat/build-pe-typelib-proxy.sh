#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-typelib-proxy.sh [OUT64]. Exit 0, otherwise the line of the check.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 CreateThread WaitForSingleObject GetExitCodeThread GetCurrentThreadId Sleep ExitProcess
library user32 PeekMessageW
library ole32 CoInitializeEx CoUninitialize CoMarshalInterThreadInterfaceInStream CoGetInterfaceAndReleaseStream
library oleaut32 SysAllocString SysFreeString SysStringLen
library advapi32 RegCreateKeyExW RegSetValueExW RegCloseKey RegDeleteTreeW
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -Wall -Wextra \
    -Werror -Wno-deprecated-non-prototype -Wno-strict-prototypes -c "$(dirname "$0")/windows_typelib_proxy.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"${1:-typelib-proxy64.exe}" "$work/test.obj" \
    "$work"/{kernel32,user32,ole32,oleaut32,advapi32}.lib
