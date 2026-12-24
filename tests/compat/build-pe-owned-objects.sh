#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-owned-objects.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    declare -A names=(
        [kernel32]="ExitProcess@4 GetLastError@0 CloseHandle@4 WaitForSingleObject@8 ReleaseMutex@4 CreateMutexExW@16 OpenMutexW@12 CreateEventExW@16 CreateSemaphoreExW@24 CreateFileMappingW@24"
        [advapi32]="InitializeSecurityDescriptor@8 SetSecurityDescriptorOwner@12 SetSecurityDescriptorGroup@12 SetSecurityDescriptorDacl@16 MakeSelfRelativeSD@12 RegOpenKeyExW@20 RegCloseKey@4"
        [shlwapi]="SHSetValueW@24 SHGetValueW@24 SHGetValueA@24 SHDeleteValueW@12 SHDeleteKeyW@8 SHQueryValueExW@24"
    )
    for dll in "${!names[@]}"; do
        local list=(${names[$dll]})
        [[ $machine == x64 ]] && list=("${list[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_owned_objects.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work"/{kernel32,advapi32,shlwapi}.lib
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
