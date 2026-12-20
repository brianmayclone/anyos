#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build_import_library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
build_import_library kernel32 ExitProcess TerminateProcess Sleep CloseHandle GetLastError GetProcessId CreatePipe CreateFileMappingW GetHandleInformation \
    SetHandleInformation GetCommandLineW CreateProcessW WaitForSingleObject GetExitCodeProcess \
    InitializeProcThreadAttributeList UpdateProcThreadAttribute DeleteProcThreadAttributeList
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_attributes.c" -o "$work/attributes.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/attributes.obj" "$work"/*.lib
