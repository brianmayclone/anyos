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
