#!/usr/bin/env bash
set -euo pipefail
out=${1:-hello.exe}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/kernel32.def" <<'DEF'
LIBRARY KERNEL32.dll
EXPORTS
 GetStdHandle
 WriteFile
 ReadFile
 CreateFileA
 CreateFileMappingA
 MapViewOfFile
 UnmapViewOfFile
 CloseHandle
 GetCurrentProcessId
 GetCurrentThreadId
 CreateThread
 ResumeThread
 GetExitCodeThread
 GetThreadPriority
 SetThreadPriority
 InitializeCriticalSection
 EnterCriticalSection
 TryEnterCriticalSection
 LeaveCriticalSection
 DeleteCriticalSection
 AcquireSRWLockExclusive
 TryAcquireSRWLockExclusive
 ReleaseSRWLockExclusive
 AcquireSRWLockShared
 ReleaseSRWLockShared
 SleepConditionVariableSRW
 WakeConditionVariable
 GetLastError
 SetLastError
 GetProcessHeap
 HeapAlloc
 HeapFree
 GetModuleFileNameA
 LoadLibraryA
 GetProcAddress
 CreateEventW
 SetEvent
 ResetEvent
 WaitForSingleObject
 DuplicateHandle
 FlsAlloc
 FlsSetValue
 FlsGetValue
 FlsFree
 CreateMutexW
 ReleaseMutex
 CreateSemaphoreW
 ReleaseSemaphore
 TlsAlloc
 TlsSetValue
 TlsGetValue
 TlsFree
 ExitProcess
DEF
llvm-dlltool -m i386:x86-64 -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/hello.c" -o "$tmp/hello.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"$out" "$tmp/hello.obj" "$tmp/kernel32.lib"
printf 'LIBRARY USER32.dll\nEXPORTS\n MessageBoxA\n MessageBoxW\n' > "$tmp/user32.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/user32.def" -l "$tmp/user32.lib"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/dialog.c" -o "$tmp/dialog.obj"
lld-link /entry:mainCRTStartup /subsystem:windows /nodefaultlib /out:"$(dirname "$out")/dialog.exe" "$tmp/dialog.obj" "$tmp/kernel32.lib" "$tmp/user32.lib"

dir=$(dirname "$out")
compile=(clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/windows_dll.c")
"${compile[@]}" -DLIBRARY -o "$tmp/dll.obj"
lld-link /dll /nodefaultlib /entry:dllmain /base:0x100100000 /out:"$dir/adjacent.dll" \
    /implib:"$tmp/adjacent.lib" "$tmp/dll.obj" "$tmp/kernel32.lib"
lld-link /dll /nodefaultlib /entry:dllmain /base:0x290000000 /out:"$dir/plugin.dll" \
    /implib:"$tmp/plugin.lib" "$tmp/dll.obj" "$tmp/kernel32.lib"
"${compile[@]}" -o "$tmp/client.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"$dir/tls.exe" \
    "$tmp/client.obj" "$tmp/adjacent.lib" "$tmp/kernel32.lib"
