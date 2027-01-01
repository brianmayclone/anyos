#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-folder-events.sh OUT32 OUT64
set -euo pipefail
source=$(dirname "$0")/windows_folder_events.c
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
        ReadDirectoryChangesW@32 GetOverlappedResult@16 CancelIoEx@8 CreateEventW@16 CreateThread@24 \
        WaitForSingleObject@8 GetExitCodeThread@8 CreateIoCompletionPort@16 GetQueuedCompletionStatus@20 Sleep@4 SleepEx@8 ExitProcess@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$source" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:start /out:"$out" "$tmp"/{test.obj,kernel32.lib}
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
