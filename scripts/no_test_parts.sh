#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Refuses a build with parts that only belong into images for tests.
# Usage: scripts/no_test_parts.sh BUILD
set -euo pipefail
build=$1
[[ -d $build/sysroot/System/etc && -f $build/bootx64.efi ]] || { echo "$build is not a finished build" >&2; exit 1; }
if compgen -G "$build/sysroot/System/etc/linuxkpi-*" >/dev/null; then
    echo "$build/sysroot/System/etc has settings for tests of graphics drivers" >&2
    exit 1
fi
if grep -aq 'starts by itself in a test image' "$build/bootx64.efi"; then
    echo "$build/bootx64.efi is made for a test image" >&2
    exit 1
fi
# Inspect the installed binary, including builds that reused a test artifact.
compositor="$build/sysroot/System/compositor/compositor"
[[ -f $compositor && -s $compositor ]] || { echo "Missing or empty compositor: $compositor" >&2; exit 1; }
if LC_ALL=C grep -aFq 'DESKTOP_PNG' "$compositor"; then
    echo "$compositor was built with desktop-proof" >&2
    exit 1
elif [[ $? != 1 ]]; then
    echo "Cannot check $compositor for desktop-proof" >&2
    exit 1
fi
shopt -s nullglob
kernels=("$build"/kernel/*/release/anyos_kernel.elf)
[[ ${#kernels[@]} != 0 ]] || { echo "$build has no kernel" >&2; exit 1; }
for kernel in "${kernels[@]}"; do
    # Written by kernel/build.rs
    if switches=$(grep -aoEm1 'Kernel only for tests: [a-z0-9, -]+' "$kernel"); then
        echo "$kernel: $switches" >&2
        exit 1
    fi
done
