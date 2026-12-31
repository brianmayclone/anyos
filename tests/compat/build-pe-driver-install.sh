#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-driver-install.sh INSTALL32 INSTALL64 SETUP32 SETUP64
set -euo pipefail
folder=$(dirname "$0")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() { # OUT TARGET MACHINE LIBRARIES SOURCE
    local out=$1 target=$2 machine=$3 libraries=$4 source=$folder/$5
    library() {
        local names=("${@:2}")
        [[ $machine == x64 ]] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$tmp/$1.def"
        llvm-dlltool -k -m "$libraries" -d "$tmp/$1.def" -l "$tmp/$1.lib"
    }
    library kernel32 GetLastError@0 GetCommandLineW@0 ExitProcess@4
    library advapi32 RegGetValueW@28
    library newdev DiInstallDriverW@16 DiInstallDriverA@16 UpdateDriverForPlugAndPlayDevicesW@20 \
        UpdateDriverForPlugAndPlayDevicesA@20
    library setupapi SetupDiGetClassDevsW@16 SetupDiEnumDeviceInfo@12 SetupDiGetDeviceInstanceIdW@20 \
        SetupDiGetDeviceRegistryPropertyW@28 SetupDiGetDeviceInstallParamsW@12 \
        SetupDiSetDeviceInstallParamsW@12 SetupDiBuildDriverInfoList@12 SetupDiEnumDriverInfoW@20 \
        SetupDiGetDriverInfoDetailW@24 SetupDiSetSelectedDriverW@12 SetupDiInstallDevice@8 \
        SetupDiCallClassInstaller@12 SetupDiDestroyDeviceInfoList@4 CM_Get_Device_IDW@16 \
        CM_Get_DevNode_Status@16
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$source" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" "$tmp"/{test.obj,kernel32.lib,advapi32.lib,newdev.lib,setupapi.lib}
}
build "$1" i686 x86 i386 windows_driver_install.c
build "$2" x86_64 x64 i386:x86-64 windows_driver_install.c
build "$3" i686 x86 i386 windows_driver_setup.c
build "$4" x86_64 x64 i386:x86-64 windows_driver_setup.c
