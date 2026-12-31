#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Exercise the vendor callbacks with an absent BAR, and the station layer
# with a synthetic driver. No access to host devices.
set -euo pipefail
cd "$(dirname "$0")/../../.."
python3 tests/drivers/realtek/sources.py
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export work
flags=(-std=gnu11 -O2 -ffreestanding -fms-extensions -fno-strict-aliasing -fwrapv
       -fno-stack-protector -mno-red-zone -mgeneral-regs-only -Wframe-larger-than=8192
       -Werror=frame-larger-than -Idrivers/compat/include)
# Both drivers have files of the same name, so the folder is part of it.
printf '%s\0' drivers/compat/linux/{runtime,wlan,drivers}.c drivers/compat/rtw89_platform.c third_party/rtw8[89]/*.c |
    xargs -0 -P 4 -I{} sh -c 'src=$1; shift; exec clang "$@" -w -Werror=frame-larger-than -c "$src" -o "$work/$(echo "$src" | tr / _).o"' sh {} "${flags[@]}"
for test in no_bar dead_card; do
    clang -std=gnu11 -Wall -Wextra -Wno-unused-parameter -Idrivers/compat/linux "tests/drivers/realtek/$test.c" "$work"/*.o -o "$work/$test"
    timeout 20 "$work/$test"
done
clang "${flags[@]}" -fsanitize=undefined -fsanitize-trap=undefined -g -Wall -Wno-unused-function -Idrivers/compat -Idrivers/compat/linux \
    drivers/compat/linux/{runtime,wlan}.c tests/drivers/realtek/software_scan.c -o "$work/scan"
timeout 20 "$work/scan"
