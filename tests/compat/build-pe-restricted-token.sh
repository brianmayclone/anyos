#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-restrict64.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
library kernel32 ExitProcess GetCommandLineW CloseHandle DuplicateHandle GetHandleInformation SetHandleInformation GetModuleFileNameW CreateProcessW WaitForSingleObject \
    GetExitCodeProcess ResumeThread GetLastError OpenProcess GetCurrentProcessId CreateFileW DeleteFileW \
    CreateEventW OpenEventW SetEvent CreateThread GlobalMemoryStatusEx CreateNamedPipeW LoadLibraryExW GetProcAddress
library ntdll NtQueryInformationProcess NtOpenFile NtCreateFile
library advapi32 OpenThreadToken AdjustTokenPrivileges InitializeAcl IsValidAcl AddMandatoryAce BuildTrusteeWithSidW OpenProcessToken DuplicateTokenEx CreateRestrictedToken GetTokenInformation SetTokenInformation \
    IsTokenRestricted SetThreadToken RevertToSelf CheckTokenMembership CreateProcessAsUserW
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
    -Wno-unused-parameter -c "$(dirname "$0")/windows_restricted_token.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/test.obj" \
    "$work/kernel32.lib" "$work/advapi32.lib" "$work/ntdll.lib"
