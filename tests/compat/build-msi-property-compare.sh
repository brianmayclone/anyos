#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
mkdir -p "${1:?usage: build-msi-property-compare.sh OUT}"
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
    sed '/<Media /a\
    <Property Id="CURRENT" Value="#10"/>\
    <Property Id="MinVersion" Value="#'"$minimum"'"/>\
    <Condition Message="Version requirement not met">Installed Or (CURRENT >= MinVersion)</Condition>
' "$src/windows_msi_features.wxs" >"$name.wxs"
    wixl -o "$out/$name.msi" "$name.wxs"
done
