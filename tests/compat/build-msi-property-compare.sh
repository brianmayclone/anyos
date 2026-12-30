#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
mkdir -p "${1:?usage: build-msi-property-compare.sh OUT [--mixed]}"
[[ $# == 1 || ( $# == 2 && $2 == --mixed ) ]] || exit 2
out=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
printf 'core\n' >hello.txt
printf 'optional\n' >second.txt
printf 'shared\n' >shared.txt

for name in pass block; do
    minimum=10
    if [[ $name == block ]]; then minimum=11; fi
    condition='Installed Or (CURRENT >= MinVersion)'
    if [[ ${2:-} == --mixed ]]; then
        minimum=10
        condition='Label ~= "Ä" OR CURRENT &lt;> MinVersion'
        if [[ $name == block ]]; then
            condition='Label ~&lt;> "Ä" AND CURRENT = MinVersion'
        fi
    fi
    sed '/<Media /a\
    <Property Id="CURRENT" Value="#10"/>\
    <Property Id="MinVersion" Value="#'"$minimum"'"/>\
    <Condition Message="Version requirement not met">'"$condition"'</Condition>
' "$src/windows_msi_features.wxs" >"$name.wxs"
    if [[ ${2:-} == --mixed ]]; then
        sed -i '/<Media /a\
    <Property Id="Label" Value="ä"/>' "$name.wxs"
    fi
    wixl -o "$out/$name.msi" "$name.wxs"
    if [[ ${2:-} == --mixed ]]; then
        # wixl can leave the database code page at zero for Latin-1 text.
        printf '\r\n\r\n1252\t_ForceCodepage\r\n' >_ForceCodepage.idt
        msibuild "$out/$name.msi" -i _ForceCodepage.idt
        msiinfo export "$out/$name.msi" _ForceCodepage | grep -a '^1252'
    fi
done
