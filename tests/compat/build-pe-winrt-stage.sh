#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Copy stage.msix to C:\stage.msix after wxe setup. Both clients should exit 0.
set -euo pipefail
out=${1:?expected output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 bits=$4 dll
    for dll in kernel32 combase; do
        if [[ $dll == kernel32 ]]; then
            names=(ExitProcess@4 GetFileAttributesW@4)
        else
            names=(RoInitialize@4 RoUninitialize@0 RoGetActivationFactory@12
                   RoActivateInstance@8 WindowsCreateString@12 WindowsDeleteString@4)
        fi
        [[ $machine == x64 ]] && names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${names[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_winrt_stage.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out/stage$bits.exe" "$work/test.obj" "$work"/{kernel32,combase}.lib
}
build x86 i686 i386 32
build x64 x86_64 i386:x86-64 64
PYTHONPATH="$(dirname "$0")" python3 -B - "$out/stage.msix" <<'PY'
from pathlib import Path
import sys
from test_msix_install import package
Path(sys.argv[1]).write_bytes(package([], sign=False))
PY
