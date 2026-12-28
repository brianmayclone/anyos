#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-faults.sh DIRECTORY [FLAG...]: faults32.exe and faults64.exe
# -DNO_FLOAT_TRAPS is for processors that never trap in floating-point code.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names=(ExitProcess@4 GetLastError@0 GetStdHandle@4 WriteFile@20 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 SetThreadStackGuarantee@4
    GetCurrentThreadStackLimits@8 VirtualQuery@12 AddVectoredExceptionHandler@8)
library() { # machine dll names...
    local machine=$1 dll=$2
    shift 2
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
for bits in 32 64; do
    if [[ $bits == 32 ]]; then
        target=i686; machine=i386; arch=x86; kernel=("${names[@]}"); extra=()
    else
        target=x86_64; machine=i386:x86-64; arch=x64; kernel=("${names[@]%@*}" RtlCaptureContext RtlRestoreContext)
        extra=(__C_specific_handler)
    fi
    library "$machine" kernel32 "${kernel[@]}"
    library "$machine" ucrtbase _resetstkoflw
    libs=("$work/kernel32.lib" "$work/ucrtbase.lib")
    if ((${#extra[@]})); then library "$machine" ntdll "${extra[@]}"; libs+=("$work/ntdll.lib"); fi
    clang --target="$target"-pc-windows-msvc -O1 -msse2 -ffreestanding -fno-stack-protector -mno-stack-arg-probe \
        -fms-extensions -fasync-exceptions -Xclang -funwind-tables=2 -Wall -Wextra -Werror -Wno-infinite-recursion \
        "${@:2}" -c "$(dirname "$0")/windows_faults.c" -o "$work/faults.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no \
        /out:"$1/faults$bits.exe" "$work/faults.obj" "${libs[@]}"
done
