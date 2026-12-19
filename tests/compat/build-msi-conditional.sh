#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Create a test MSI plus a PE64 client. Place the MSI at C:\multi.msi.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
out=${1:?usage: build-msi-conditional.sh OUT.msi OUT.exe}
exe=${2:?missing test client path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(
    cd "$work"
    printf 'core\n' >hello.txt
    printf 'optional\n' >second.txt
    printf 'shared\n' >shared.txt
    wixl -o multi.msi "$src/windows_msi_features.wxs"
    # wixl versions differ in support for authoring Component.Condition.
    for table in Component CustomAction InstallExecuteSequence; do
        msiinfo export multi.msi "$table" >"$table.idt"
    done
    printf 'CopyFolder\t51\tCOPIED\t[ProgramFilesFolder]\t\r\n' >>CustomAction.idt
    printf 'CopyFolder\tVersionNT>=600\t750\r\n' >>InstallExecuteSequence.idt
    awk 'BEGIN{FS=OFS="\t"} $1=="Example"{$5="COPIED"} $1=="Optional"{$5="NOT COPIED"} {print}' \
        Component.idt >tmp.idt
    mv tmp.idt Component.idt
    msibuild multi.msi -i Component.idt -i CustomAction.idt -i InstallExecuteSequence.idt
)
cp "$work/multi.msi" "$out"
bash "$src/build-pe-msi-database.sh" "$exe" --features -DWXE_CONDITIONAL_MSI
