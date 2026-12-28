#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-continue-handler.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local names=(ExitProcess@4 GetLastError@0 AddVectoredExceptionHandler@8 RemoveVectoredExceptionHandler@4
        AddVectoredContinueHandler@8 RemoveVectoredContinueHandler@4 RaiseException@16
        CreateIoCompletionPort@16 PostQueuedCompletionStatus@16 GetQueuedCompletionStatusEx@24)
    if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "${names[@]}" >"$tmp/k.def"
    llvm-dlltool -m "$arch" -k -d "$tmp/k.def" -l "$tmp/k.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_continue_handler.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /safeseh:no /out:"$out" \
        "$tmp/test.obj" "$tmp/k.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
