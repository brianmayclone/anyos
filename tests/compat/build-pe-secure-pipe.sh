#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetLastError GetHandleInformation CloseHandle \
    CreateIoCompletionPort GetQueuedCompletionStatus CancelIoEx \
    LocalFree CreateNamedPipeW CreateFileW ReadFile WriteFile PeekNamedPipe >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS BuildExplicitAccessWithNameW BuildSecurityDescriptorW \
    InitializeSecurityDescriptor SetSecurityDescriptorDacl \
    ConvertStringSecurityDescriptorToSecurityDescriptorW >"$work/advapi32.def"
for dll in kernel32 advapi32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_secure_pipe.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/client.obj" "$work/kernel32.lib" "$work/advapi32.lib"
