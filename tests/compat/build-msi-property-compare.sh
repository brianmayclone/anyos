#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
mkdir -p "${1:?usage: build-msi-property-compare.sh OUT [--mixed|--registry]}"
[[ $# == 1 || ( $# == 2 && ( $2 == --mixed || $2 == --registry ) ) ]] || exit 2
out=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
printf 'core\n' >hello.txt
printf 'optional\n' >second.txt
printf 'shared\n' >shared.txt

cases=(pass block)
if [[ ${2:-} == --registry ]]; then cases+=(missing); fi
for name in "${cases[@]}"; do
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
    elif [[ ${2:-} == --registry ]]; then
        sed -i '/<Property Id="CURRENT"/d' "$name.wxs"
    fi
    wixl -o "$out/$name.msi" "$name.wxs"
    if [[ ${2:-} == --mixed ]]; then
        # wixl can leave the database code page at zero for Latin-1 text.
        printf '\r\n\r\n1252\t_ForceCodepage\r\n' >_ForceCodepage.idt
        msibuild "$out/$name.msi" -i _ForceCodepage.idt
        msiinfo export "$out/$name.msi" _ForceCodepage | grep -a '^1252'
    elif [[ ${2:-} == --registry ]]; then
        package="$out/$name.msi"
        value=CurrentMajorVersionNumber
        if [[ $name == missing ]]; then value=MissingMajorVersionProbe; fi
        for table in AppSearch RegLocator InstallExecuteSequence; do
            msiinfo export "$package" "$table" >"$table.idt"
        done
        printf 'CURRENT\tMajorVersion\r\n' >>AppSearch.idt
        printf 'MajorVersion\t2\tSoftware\\Microsoft\\Windows NT\\CurrentVersion\t%s\t18\r\n' "$value" >>RegLocator.idt
        sed -i '/^AppSearch\t/d' InstallExecuteSequence.idt
        printf 'AppSearch\t\t25\r\n' >>InstallExecuteSequence.idt
        msibuild "$package" -i RegLocator.idt -i AppSearch.idt -i InstallExecuteSequence.idt
    fi
done
