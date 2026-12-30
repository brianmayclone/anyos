#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-msi-session.sh FILE32.exe FILE64.exe
# Put a package at C:\Session.msi and optionally its matching DLL alongside
# the executable as Action.dll. To check a BOOL-valued action, build with
# WXE_PROBE_ACTION=IsTabletPC build-pe-msi-session.sh a.exe b.exe '-DWXE_PROBE_PROPERTY=L"IsTabletPC"'
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    shift 4
    local kernel=(ExitProcess@4)
    if [[ $machine == x86 ]]; then kernel+=(LoadLibraryA@4 GetProcAddress@8 FreeLibrary@4); fi
    local msi=('MsiSetExternalUIA@12 @136 NONAME' 'MsiCloseHandle@4 @8 NONAME' 'MsiGetActiveDatabase@4 @49 NONAME'
               'MsiGetPropertyW@16 @74 NONAME' 'MsiOpenPackageW@8 @94 NONAME'
               'MsiOpenDatabaseW@12 @92 NONAME' 'MsiDatabaseOpenViewW@12 @32 NONAME'
               'MsiViewExecute@8 @159 NONAME' 'MsiViewFetch@8 @160 NONAME' 'MsiRecordReadStream@16 @120 NONAME'
               'MsiRecordSetStringW@12 @125 NONAME' 'MsiRecordDataSize@8 @114 NONAME'
               'MsiOpenProductA@8 @95 NONAME' 'MsiOpenProductW@8 @96 NONAME'
               'MsiGetProductInfoA@16 @67 NONAME'
               'MsiSetPropertyW@12 @145 NONAME' 'MsiGetProductInfoW@16 @70 NONAME'
               'MsiQueryProductStateA@4 @112 NONAME'
               'MsiQueryProductStateW@4 @113 NONAME')
    if [[ $machine == x64 ]]; then
        kernel=("${kernel[@]%@*}")
        msi=("${msi[@]/@+([0-9]) / }")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    printf '%s\n' 'LIBRARY msi.dll' EXPORTS "${msi[@]}" >"$work/msi.def"
    local messages=(MsiCreateRecord@4 MsiRecordSetInteger@12 MsiRecordGetInteger@8
                    MsiSetExternalUIRecord@16 MsiSetExternalUIW@12 MsiProcessMessage@12)
    if [[ $machine == x64 ]]; then messages=("${messages[@]%@*}"); fi
    printf '%s\n' "${messages[@]}" >>"$work/msi.def"
    local libs=(kernel32 msi)
    if [[ -n ${WXE_PROBE_ACTION:-} ]]; then
        [[ $WXE_PROBE_ACTION =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]]
        local symbol=$WXE_PROBE_ACTION
        if [[ $machine == x86 ]]; then symbol+=@4; fi
        printf '%s\n' 'LIBRARY Action.dll' EXPORTS "$symbol" >"$work/action.def"
        libs+=(action)
        set -- "-DWXE_PROBE_ACTION=$WXE_PROBE_ACTION" "$@"
    fi
    for dll in "${libs[@]}"; do
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror "$@" -c "$(dirname "$0")/windows_msi_session.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/test.obj" "$work"/*.lib
}
shopt -s extglob
build x86 i686 i386 "$1" "${@:3}"
build x64 x86_64 i386:x86-64 "$2" "${@:3}"
