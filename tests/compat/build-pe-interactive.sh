#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-interactive.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() { # OUT TARGET MACHINE LIBRARIES
    library() {
        local names=("${@:2}")
        [[ $machine == x64 ]] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$tmp/$1.def"
        llvm-dlltool -k -m "$libraries" -d "$tmp/$1.def" -l "$tmp/$1.lib"
    }
    local out=$1 target=$2 machine=$3 libraries=$4
    library kernel32 ExitProcess@4 CreateMutexW@12 CloseHandle@4 GetLastError@0 GetModuleFileNameW@12 \
        GetCommandLineW@0 Sleep@4 WTSGetActiveConsoleSessionId@0
    library wtsapi32 WTSQueryUserToken@8
    library advapi32 OpenProcessToken@12 GetTokenInformation@20 CheckTokenMembership@12 EqualSid@8 InitializeAcl@12 \
        AddAccessAllowedAce@16 InitializeSecurityDescriptor@8 SetSecurityDescriptorDacl@16 \
        DuplicateToken@12 CreateRestrictedToken@36 OpenSCManagerW@12 CreateServiceW@52 StartServiceW@12 \
        QueryServiceStatus@8 DeleteService@4 StartServiceCtrlDispatcherW@4 RegisterServiceCtrlHandlerW@8 \
        SetServiceStatus@8
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_interactive.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" \
        "$tmp/test.obj" "$tmp"/{kernel32,advapi32,wtsapi32}.lib
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
