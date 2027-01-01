#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the mixed-view fixture for #2691. Each executable needs a fresh
# disposable guest with both MSI files in C:\. Needs wixl and msiinfo.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
out=$(cd "${1:?usage: build-pe-msi-shared.sh OUTDIR}" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
printf first >first.txt
printf second >second.txt
printf partner >partner.txt
sed '/RegistryValue Id="FirstValue"/d' "$src/windows_msi_shared.wxs" >shared.wxs
sed 's/Win64="yes"/Win64="no"/' "$src/windows_msi_partner.wxs" >partner.wxs

# Check the actual tables. A package architecture default can silently
# turn both writers into 64-bit components.
check_package() {
    local package=$1 component=$2 flags=$3 value=$4
    wixl -a x64 -D SOFTWARE_CONTROL=1 -o "$package.msi" "$package.wxs"
    msiinfo export "$package.msi" Component | tr -d '\r' |
        awk -F '\t' -v id="$component" -v flags="$flags" '
            NR > 3 && $1 == id { print; if ($4 == flags) found++ }
            END { exit found != 1 }'
    msiinfo export "$package.msi" Registry | tr -d '\r' |
        awk -F '\t' -v id="$component" -v value="$value" '
            NR > 3 {
                print
                if ($2 != 2 || $4 != "Marker" || $6 != id) bad=1
                if ($3 == "SYSTEM\\WxeShared2673" && $5 == "second-value") sys++
                if ($3 == "SOFTWARE\\WxeShared2673" && $5 == value) soft++
            }
            END { exit bad || NR != 5 || sys != 1 || soft != 1 }'
}
check_package shared Second 256 x64
check_package partner Partner 0 x86-partner
for first in shared partner; do
    flags=(-DTWO_PRODUCTS -DSOFTWARE_CONTROL -DTRACE_CLAIMS)
    if [[ $first == partner ]]; then flags+=(-DINSTALL_PARTNER_FIRST); fi
    for remove in shared partner; do
        mask=1
        if [[ $remove == partner ]]; then mask=2; fi
        bash "$src/build-pe-msi-database.sh" "$first-$remove.exe" --shared "${flags[@]}" -DORDER_MASK="$mask"
    done
done
sha256sum ./*.msi ./*.exe
cp ./*.msi ./*.exe "$out/"
