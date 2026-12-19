#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
src=buildsystem/mkimage/src
cc_args=(-std=c99 -D_POSIX_C_SOURCE=200809L -ffunction-sections -I"$src")
cc "${cc_args[@]}" -Dmain=mkimage_main -c "$src/mkimage.c" -o "$work/helpers.o"
cc "${cc_args[@]}" -Wl,--gc-sections tests/compat/mkimage_exfat.c "$src/exfat.c" \
    "$work/helpers.o" -o "$work/check"
"$work/check"
