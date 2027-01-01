#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-restricted-token.sh OUT64 [OUT32]
set -euo pipefail
kernel32=(ExitProcess:4 GetCommandLineW:0 CloseHandle:4 DuplicateHandle:28 GetHandleInformation:8
    SetHandleInformation:12 GetModuleFileNameW:12 CreateProcessW:40 WaitForSingleObject:8 GetExitCodeProcess:8
    ResumeThread:4 GetLastError:0 OpenProcess:12 GetCurrentProcessId:0 CreateFileW:28 DeleteFileW:4 CreateEventW:16
    OpenEventW:12 SetEvent:4 CreateThread:24 GlobalMemoryStatusEx:4 CreateNamedPipeW:32 LoadLibraryExW:12
    GetProcAddress:8)
ntdll=(NtQueryInformationProcess:20 NtOpenFile:24 NtCreateFile:44)
advapi32=(OpenThreadToken:16 AdjustTokenPrivileges:24 InitializeAcl:12 IsValidAcl:4 AddMandatoryAce:20
    BuildTrusteeWithSidW:8 OpenProcessToken:12 DuplicateTokenEx:24 CreateRestrictedToken:36 GetTokenInformation:20
    SetTokenInformation:16 IsTokenRestricted:4 SetThreadToken:8 RevertToSelf:0 CheckTokenMembership:12
    CreateProcessAsUserW:44)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() { # target, machine, output
    local dll item
    for dll in kernel32 ntdll advapi32; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$2" = i386 ]; then echo "${item%:*}@${item#*:}"; else echo "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -k -m "$2" -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -Wno-unused-parameter -c "$(dirname "$0")/windows_restricted_token.c" -o "$work/test.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" "$work/test.obj" "$work"/*.lib
}
build x86_64 i386:x86-64 "${1:-restrict64.exe}"
if [ -n "${2:-}" ]; then build i686 i386 "$2"; fi
