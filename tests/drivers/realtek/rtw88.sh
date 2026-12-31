#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Supply the rtw88 source directory from Linux v6.12. No firmware or hardware.
set -euo pipefail
src=$(realpath "${1:?pass the Linux rtw88 source directory}")
cd "$(dirname "$0")/../../.."
hashes=$PWD/tests/drivers/realtek/rtw88.sha256
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Compile exactly the verified files, even in a larger Linux checkout.
mkdir "$work/src"
while read -r digest file; do
    cp "$src/$file" "$work/src/$file"
done < "$hashes"
src="$work/src"
(cd "$src" && sha256sum --strict -c "$hashes")
flags=(-std=gnu11 -O2 -ffreestanding -fms-extensions -fno-strict-aliasing -fwrapv
       -ffunction-sections -fdata-sections -Idrivers/compat/include -Idrivers/compat/linux -I"$src")
# Link the real chip descriptions to the PCI tables before running the
# isolated matcher. The common MAC and PCI transport are still external.
objects=()
for file in drivers/compat/linux/{runtime,wlan}.c "$src"/{fw,tx,rx}.c "$src"/rtw{8821c,8822b,8822c}{,_table,e}.c; do
    obj="$work/$(basename "$file").o"
    clang "${flags[@]}" --target=x86_64-unknown-none -fno-pic -mcmodel=kernel \
        -mno-red-zone -mgeneral-regs-only -fno-stack-protector \
        -Wframe-larger-than=8192 -Werror=frame-larger-than -Wno-address-of-packed-member -c "$file" -o "$obj"
    objects+=("$obj")
done
ld.lld -r "${objects[@]}" -o "$work/chips.o"
nm --defined-only "$work/chips.o" > "$work/defined"
grep -Eq " T rtw_fw_c2h_cmd_handle$" "$work/defined"
for chip in 8821c 8822b 8822c; do
    grep -Eq " [DR] rtw${chip}_hw_spec$" "$work/defined"
    grep -Eq " T lx_driver_rtw_${chip}e_driver$" "$work/defined"
done
nm -u "$work/chips.o" > "$work/undefined"
if grep -E ' (rtw_?8821c|rtw_?8822[bc])' "$work/undefined"; then
    echo "Missing chip or table definition" >&2
    exit 1
fi
echo "PASS three chip modules, tables, PCI drivers, firmware commands, TX, RX and compatibility layer (partial link)"
clang "${flags[@]}" -Wno-address-of-packed-member -Wl,--gc-sections drivers/compat/linux/{runtime,wlan}.c \
    "$src"/tx.c "$src"/rtw{8821ce,8822be,8822ce}.c tests/drivers/realtek/{rtw88,firmware_request,reports}.c -o "$work/check"
timeout 10 "$work/check"
