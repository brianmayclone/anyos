#!/usr/bin/env bash
set -euo pipefail
out=${1:-i386.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/kernel32.def" <<'DEF'
LIBRARY KERNEL32.dll
EXPORTS
 Sleep@4
 GetCurrentThreadId@0
 GetCurrentProcessId@0
 SetLastError@4
 GetLastError@0
 GetStdHandle@4
 WriteFile@20
 GetProcessHeap@0
 HeapAlloc@12
 HeapFree@12
 GetCommandLineA@0
 GetModuleHandleA@4
 GetProcAddress@8
 IsWow64Process@8
 IsProcessorFeaturePresent@4
 TlsAlloc@0
 TlsGetValue@4
 TlsSetValue@8
 TlsFree@4
 GetEnvironmentStringsW@0
 FreeEnvironmentStringsW@4
 VerSetConditionMask@16
 VerifyVersionInfoW@16
 CreateProcessW@40
 WaitForSingleObject@8
 GetExitCodeProcess@8
 CloseHandle@4
 GetThreadTimes@20
 GetProcessTimes@20
 MultiByteToWideChar@24
 WideCharToMultiByte@32
 LocalFree@4
DEF
printf 'LIBRARY USER32.dll\nEXPORTS\n MessageBoxW@16\n' > "$work/gui.def"
llvm-dlltool -m i386 -k -d "$work/gui.def" -l "$work/gui.lib"
printf 'LIBRARY SHELL32.dll\nEXPORTS\n CommandLineToArgvW@8\n' > "$work/shell.def"
llvm-dlltool -m i386 -k -d "$work/shell.def" -l "$work/shell.lib"
cat > "$work/ucrtbase.def" <<'DEF'
LIBRARY ucrtbase.dll
EXPORTS
 _configure_narrow_argv
 _configure_wide_argv
 __p___argc
 __p___argv
 __p___wargv
 _controlfp_s
 __initialize_lconv_for_unsigned_char
DEF
llvm-dlltool -m i386 -d "$work/ucrtbase.def" -l "$work/ucrtbase.lib"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_i386.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /include:__tls_used \
    /base:0x400000 /dynamicbase /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/ucrtbase.lib" "$work/shell.lib" "$work/gui.lib"

cat > "$work/kernel64.def" <<'DEF'
LIBRARY KERNEL32.dll
EXPORTS
 ExitProcess
 GetCurrentProcessId
 IsWow64Process
DEF
llvm-dlltool -m i386:x86-64 -d "$work/kernel64.def" -l "$work/kernel64.lib"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_child64.c" -o "$work/child.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$(dirname "$out")/child64.exe" "$work/child.obj" "$work/kernel64.lib"
