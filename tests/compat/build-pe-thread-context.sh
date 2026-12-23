#!/usr/bin/env bash
# Build the test for the registers of Win64 threads.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
{ printf 'LIBRARY kernel32.dll\nEXPORTS\n'
  printf ' %s\n' ExitProcess CreateThread OpenThread SuspendThread ResumeThread GetThreadContext SetThreadContext \
      WaitForSingleObject GetExitCodeThread CloseHandle SetEvent CreateEventW GetLastError Sleep; } > "$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -O2 -masm=intel -ffreestanding -fno-builtin -mno-stack-arg-probe -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_thread_context.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work/kernel32.lib"
