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
build_import_library kernel32 ExitProcess CloseHandle GetLastError
build_import_library ktmw32 CreateTransaction CommitTransaction RollbackTransaction
build_import_library advapi32 RegCreateKeyExW RegCreateKeyTransactedW RegCloseKey RegOpenKeyExW \
    RegSetValueExW RegQueryValueExW RegDeleteKeyW
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_transaction.c" -o "$work/tx.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/tx.obj" "$work"/*.lib
