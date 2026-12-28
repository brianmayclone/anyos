#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-updater-calls.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
k=(ExitProcess@4 GetLastError@0 GetVolumeNameForVolumeMountPointW@12 GetVolumePathNamesForVolumeNameW@16
    WerRegisterMemoryBlock@8 WerUnregisterMemoryBlock@4 IsSystemResumeAutomatic@0 GetModuleHandleW@4 LocalFree@4)
a=(OpenSCManagerW@12 CreateServiceW@52 OpenServiceW@12 DeleteService@4 CloseServiceHandle@4 EnumDependentServicesW@24
    StartTraceW@12 ControlTraceW@20 EnableTraceEx@48 OpenTraceW@4 ProcessTrace@16 CloseTrace@8
    ConvertStringSecurityDescriptorToSecurityDescriptorA@16 ConvertStringSecurityDescriptorToSecurityDescriptorW@16)
g=(AddFontResourceW@4 RemoveFontResourceW@4)
library() { # machine arch dll names...
    local machine=$1 arch=$2 dll=$3
    shift 3
    local list=("$@")
    [[ $machine == x64 ]] && list=("${list[@]%@*}")
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() { # machine target arch out
    library "$1" "$3" kernel32 "${k[@]}"
    library "$1" "$3" advapi32 "${a[@]}"
    library "$1" "$3" gdi32 "${g[@]}"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_updater_calls.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib,advapi32.lib,gdi32.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
