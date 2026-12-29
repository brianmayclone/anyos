#!/usr/bin/env bash
# Two otherwise identical MSI packages with InstallShield component metadata.
set -euo pipefail
source_dir=$(cd "$(dirname "$0")" && pwd)
mkdir "$1"
cd "$1"
bash "$source_dir/build-pe-msi-action.sh" actions x86 --scheduled
cp actions/RequireFlag.msi plain.msi
for name in valid invalid; do
    # MSI encodes NULL as a zero word. Numeric zero has the high bit set.
    os=""
    if [[ $name == invalid ]]; then os=1; fi
    printf 'Component_\tOS\tLanguage\tFilterProperty\r\ns72\tI4\tS0\tS72\r\nISComponentExtended\tComponent_\r\nExample\t%s\t\tDemoFilter\r\n' "$os" >filter.idt
    cp plain.msi "$name.msi"
    msibuild "$name.msi" -i filter.idt
    msiinfo export "$name.msi" ISComponentExtended
done
