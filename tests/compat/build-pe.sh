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
 CloseHandle
 GetCurrentProcessId
 GetCurrentThreadId
 GetLastError
 SetLastError
 GetProcessHeap
 HeapAlloc
 HeapFree
 ExitProcess
DEF
llvm-dlltool -m i386:x86-64 -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/hello.c" -o "$tmp/hello.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"$out" "$tmp/hello.obj" "$tmp/kernel32.lib"
printf 'LIBRARY USER32.dll\nEXPORTS\n MessageBoxA\n MessageBoxW\n' > "$tmp/user32.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/user32.def" -l "$tmp/user32.lib"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/dialog.c" -o "$tmp/dialog.obj"
lld-link /entry:mainCRTStartup /subsystem:windows /nodefaultlib /out:"$(dirname "$out")/dialog.exe" "$tmp/dialog.obj" "$tmp/kernel32.lib" "$tmp/user32.lib"
