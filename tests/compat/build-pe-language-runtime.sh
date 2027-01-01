#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-language-runtime.sh OUT32 OUT64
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
    library kernel32 ExitProcess@4 GetLastError@0 GetEnabledXStateFeatures@0 InitializeContext@16 \
        SetXStateFeaturesMask@12 LocateXStateFeature@12 CopyContext@12 GetActiveProcessorGroupCount@0 \
        FindNLSStringEx@40 FindStringOrdinal@24 K32EnumProcessModulesEx@20 GetModuleHandleW@4 \
        GetSystemTimes@12 GetThreadIOPendingFlag@8 CancelSynchronousIo@4
    library ucrtbase _wremove _wrename iswascii iswupper _wcserror_s __strncnt _flushall acosh asinh atanh fma cbrtf \
        $([[ $machine == x64 ]] || echo __libm_sse2_atan2 __libm_sse2_sin)
    clang --target="$target-pc-windows-msvc" -Os -msse2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_language_runtime.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" \
        "$tmp/test.obj" "$tmp"/{kernel32,ucrtbase}.lib
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
