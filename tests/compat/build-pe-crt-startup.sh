#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 ExitProcess
imports ucrtbase __p___argc __p___argv __p___wargv __p__environ __p__wenviron _errno \
    _get_initial_narrow_environment _get_initial_wide_environment
imports api-ms-win-crt-runtime-l1-1-0 _configure_narrow_argv _configure_wide_argv \
    _initialize_narrow_environment _initialize_wide_environment
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crt_startup.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$work/test.obj" "$work"/*.lib
