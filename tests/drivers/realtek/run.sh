#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Exercise the vendor callbacks with an absent BAR. No access to host devices.
set -euo pipefail
cd "$(dirname "$0")/../../.."
python3 tests/drivers/realtek/sources.py
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
flags=(-std=gnu11 -O2 -ffreestanding -fms-extensions -fno-strict-aliasing -fwrapv
       -fno-stack-protector -mno-red-zone -mgeneral-regs-only -Wframe-larger-than=8192
       -Werror=frame-larger-than -Idrivers/compat/include)
for file in drivers/compat/linux/{runtime,wlan,drivers}.c drivers/compat/rtw89_platform.c third_party/rtw89/*.c; do
    clang "${flags[@]}" -w -Werror=frame-larger-than -c "$file" -o "$work/$(basename "$file").o"
done
clang -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Idrivers/compat/linux tests/drivers/realtek/no_bar.c "$work"/*.o -o "$work/test"
"$work/test"
