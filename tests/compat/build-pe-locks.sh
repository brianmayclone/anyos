#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-locks.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local names=(ExitProcess@4 GetCurrentThreadId@0 GetStdHandle@4 WriteFile@20 CloseHandle@4 CreateThread@24
        CreateEventA@16 CreateMutexA@12 CreateSemaphoreA@16 SetEvent@4 ResetEvent@4 ReleaseMutex@4 ReleaseSemaphore@12
        WaitForSingleObject@8 WaitForMultipleObjects@16 Sleep@4 QueryPerformanceCounter@4 QueryPerformanceFrequency@4
        InitializeCriticalSection@4 EnterCriticalSection@4 TryEnterCriticalSection@4 LeaveCriticalSection@4
        DeleteCriticalSection@4 AcquireSRWLockExclusive@4 AcquireSRWLockShared@4 ReleaseSRWLockExclusive@4
        ReleaseSRWLockShared@4 SleepConditionVariableCS@12 SleepConditionVariableSRW@16 WakeConditionVariable@4
        WakeAllConditionVariable@4)
    [[ $machine == x64 ]] && names=("${names[@]%@*}")
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "${names[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -O2 -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_locks.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
