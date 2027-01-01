#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-open-directory.sh OUT32 OUT64
set -euo pipefail
source=$(dirname "$0")/windows_open_directory.c
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() { # OUT TARGET MACHINE LIBRARIES
    local out=$1 target=$2 machine=$3 libraries=$4
    library() {
        local names=("${@:2}")
        [[ $machine == x64 ]] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$tmp/$1.def"
        llvm-dlltool -k -m "$libraries" -d "$tmp/$1.def" -l "$tmp/$1.lib"
    }
    library kernel32 CreateFileW@28 CloseHandle@4 CreateDirectoryW@8 RemoveDirectoryW@4 DeleteFileW@4 GetLastError@0 \
        CreateIoCompletionPort@16 GetQueuedCompletionStatus@20 ReadDirectoryChangesW@32 CancelIoEx@8 CreateThread@24 \
        WaitForSingleObject@8 GetExitCodeThread@8 Sleep@4 GetFileInformationByHandleEx@16 ExitProcess@4
    library ntdll NtQueryDirectoryFile@44
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$source" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" "$tmp"/{test.obj,kernel32.lib,ntdll.lib}
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
