#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-activation-wake.sh [OUT32 [OUT64]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local kernel=(Sleep@4 ExitProcess@4 GetCurrentProcessId@0 GetCommandLineW@0 GetModuleFileNameW@12 CreateProcessW@40
        CreateThread@24 WaitForSingleObject@8 CloseHandle@4 CreateEventW@16 SetEvent@4 QueryPerformanceCounter@4 QueryPerformanceFrequency@4
        GetStdHandle@4 WriteFile@20)
    local ole=(CoInitializeEx@8 CoRegisterClassObject@20 CoRevokeClassObject@4 CoGetClassObject@20
        CoWaitForMultipleHandles@20)
    if [[ $machine == x64 ]]; then
        kernel=("${kernel[@]%@*}")
        ole=("${ole[@]%@*}")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    printf '%s\n' 'LIBRARY ole32.dll' EXPORTS "${ole[@]}" >"$work/ole32.def"
    for dll in kernel32 ole32; do
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -fno-builtin -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_activation_wake.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/ole32.lib"
}
build x86 i686 i386 "${1:-activationwake32.exe}"
build x64 x86_64 i386:x86-64 "${2:-activationwake64.exe}"
