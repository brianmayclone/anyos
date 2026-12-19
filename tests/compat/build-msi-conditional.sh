#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Create a test MSI plus a PE64 client. Place the MSI at C:\multi.msi.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
out=${1:?usage: build-msi-conditional.sh OUT.msi OUT.exe}
exe=${2:?missing test client path}
extra=()
assembly=AnyMsi.Probe
if [[ ${3:-} == --assembly-long ]]; then
    # Exercise expansion of punctuation in registry components, including
    # a lookup with different letter case and a local assembly context.
    for ((i=0; i<12; ++i)); do assembly+=.Long.Name; done
    extra+=("-DWXE_ASSEMBLY_NAME=L\"${assembly,,}\"")
fi
if [[ ${3:-} == --appsearch ]]; then extra+=(-DWXE_APPSEARCH); fi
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
    if [[ ${3:-} == --assembly || ${3:-} == --assembly-long ]]; then
        printf 'Component_\tFeature_\tFile_Manifest\tFile_Application\tAttributes\r\ns72\ts38\tS72\tS72\tI2\r\nMsiAssembly\tComponent_\r\n' >MsiAssembly.idt
        printf 'Example\tMain\tHello\t\t\r\nOptional\tExtra\tSecond\tSharedFile\t0\r\n' >>MsiAssembly.idt
        printf 'Component_\tName\tValue\r\ns72\ts255\ts255\r\nMsiAssemblyName\tComponent_\tName\r\n' >MsiAssemblyName.idt
        for id in Example Optional; do
            printf '%s\tname\t%s\r\n%s\tversion\t1.0.0.0\r\n%s\tculture\tneutral\r\n' "$id" "$assembly" "$id" "$id" >>MsiAssemblyName.idt
        done
        printf 'MsiUnpublishAssemblies\t\t1750\r\nMsiPublishAssemblies\t\t6250\r\n' >>InstallExecuteSequence.idt
        msibuild multi.msi -i MsiAssembly.idt -i MsiAssemblyName.idt
    elif [[ ${3:-} == --mixed-hashes ]]; then
        msiinfo export multi.msi File >File.idt
        awk 'BEGIN{FS=OFS="\t"} $1=="Hello"{$5="1.0.0.0"} {print}' File.idt >Versioned.idt
        msibuild multi.msi -i Versioned.idt -q "DELETE FROM \`MsiFileHash\` WHERE \`File_\` = 'Hello'"
    elif [[ ${3:-} == --target-names ]]; then
        msiinfo export multi.msi Directory >Directory.idt
        msiinfo export multi.msi File >File.idt
        sed -i 's/\tMsiFeatures\r$/\tMSIFEA~1|MsiFeatures:MSIFEA~1\r/' Directory.idt
        sed -i 's/\thello.txt\t/\tHELLO~1.TXT|Long target file name exceeding fifty four characters for this test.txt\t/' File.idt
        msibuild multi.msi -i Directory.idt -i File.idt
    elif [[ ${3:-} == --feature-level ]]; then
        msiinfo export multi.msi Feature >Feature.idt
        awk 'BEGIN{FS=OFS="\t"} $1=="Extra"{$8="24\r"} {print}' Feature.idt >Flags.idt
        printf 'Feature_\tLevel\tCondition\r\ns38\ti2\ts255\r\nCondition\tFeature_\tLevel\r\n' >Condition.idt
        printf 'Extra\t1\tCOPIED AND REMOVE~<>"ALL"\r\n' >>Condition.idt
        msibuild multi.msi -i Flags.idt -i Condition.idt
    else
        mv tmp.idt Component.idt
    fi
    if (( ${#extra[@]} )); then
        msiinfo export multi.msi AppSearch >AppSearch.idt
        msiinfo export multi.msi RegLocator >RegLocator.idt
        printf 'AppSearch\t\t400\r\n' >>InstallExecuteSequence.idt
        for id in VIEW32 VIEW64 ABSENT; do
            ty=2
            name=Value
            if [[ $id == VIEW64 ]]; then ty=18; fi
            if [[ $id == ABSENT ]]; then name=Missing; fi
            printf '%s\tLoc%s\r\n' "$id" "$id" >>AppSearch.idt
            printf 'Loc%s\t2\tSOFTWARE\\anyOSMsiSearch\t%s\t%s\r\n' "$id" "$name" "$ty" >>RegLocator.idt
        done
        printf 'Signature_\tParent\tPath\tDepth\r\ns72\tS72\tS255\tI2\r\nDrLocator\tSignature_\r\n' >DrLocator.idt
        printf 'WindowsPath\t\t[WindowsFolder]\t\r\nAbsentPath\t\t[WindowsFolder]NoSuchFolderXYZ\t0\r\n' >>DrLocator.idt
        printf 'LocFile\t2\tSOFTWARE\\anyOSMsiSearch\tFilePath\t1\r\n' >>RegLocator.idt
        printf 'WINFOUND\tWindowsPath\r\nNOTHERE\tAbsentPath\r\nPARENTDIR\tLocFile\r\n' >>AppSearch.idt
        sed -i 's/\tCOPIED\tHello/\tCOPIED AND VIEW32="#32" AND VIEW64="#64" AND NOT ABSENT AND WINFOUND AND NOT NOTHERE AND PARENTDIR\tHello/' Component.idt
        printf 'Signature\tFileName\tMinVersion\tMaxVersion\tMinSize\tMaxSize\tMinDate\tMaxDate\tLanguages\r\ns72\ts255\tS20\tS20\tI4\tI4\tI4\tI4\tS255\r\nSignature\tSignature\r\n' >Signature.idt
        printf 'SystemFile\tkernel32.dll\t\t\t\t\t\t\t\r\n' >>Signature.idt
        printf 'SystemPath\t\t[System64Folder]\t1\r\nSystemFile\tSystemPath\t\t\r\n' >>DrLocator.idt
        printf 'SYSTEMFILE\tSystemFile\r\nUNBOUND\tLocUnbound\r\n' >>AppSearch.idt
        printf 'LocUnbound\t2\t[UNSET_KEY]\tTest\t18\r\n' >>RegLocator.idt
        msibuild multi.msi -i DrLocator.idt -i RegLocator.idt -i AppSearch.idt -i Signature.idt
    fi
    if [[ ${3:-} == --registry ]]; then
        msiinfo export multi.msi Registry >Registry.idt
        printf 'RemoveRegistryValues\t\t2600\r\nWriteRegistryValues\t\t5000\r\n' >>InstallExecuteSequence.idt
        printf 'APath\t1\tSOFTWARE\\anyOSMsiTest\tPath\t[#SharedFile]\tShared\r\n' >>Registry.idt
        printf 'BVersion\t1\tSOFTWARE\\anyOSMsiTest\tVersion\t#42\tShared\r\n' >>Registry.idt
        printf 'CMain\t1\tSOFTWARE\\anyOSMsiTest\tMain\t#xFE09\tExample\r\n' >>Registry.idt
        msibuild multi.msi -i Registry.idt
    fi
    msibuild multi.msi -i Component.idt -i CustomAction.idt -i InstallExecuteSequence.idt
)
cp "$work/multi.msi" "$out"
if [[ ${3:-} == --registry ]]; then
    bash "$src/build-pe-msi-database.sh" "$exe" --registry
elif [[ ${3:-} == --assembly || ${3:-} == --assembly-long ]]; then
    bash "$src/build-pe-msi-database.sh" "$exe" --features -DWXE_ASSEMBLY "${extra[@]}"
elif [[ ${3:-} == --mixed-hashes ]]; then
    bash "$src/build-pe-msi-database.sh" "$exe" --features
elif [[ ${3:-} == --target-names ]]; then
    bash "$src/build-pe-msi-database.sh" "$exe" --features -DWXE_TARGET_NAMES
elif [[ ${3:-} == --feature-level ]]; then
    bash "$src/build-pe-msi-database.sh" "$exe" --features -DWXE_FEATURE_LEVEL
else
    bash "$src/build-pe-msi-database.sh" "$exe" --features -DWXE_CONDITIONAL_MSI "${extra[@]}"
fi
