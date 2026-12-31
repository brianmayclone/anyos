#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Output the PE64 probe, matching PE32 probe for x86 actions, and a test MSI.
set -euo pipefail
mkdir -p "$1"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
client_flags=()
if [[ ${3:-} == --privilege ]]; then client_flags+=(-DWXE_MSI_PRIVILEGE); fi
bash "$src/build-pe-msi-database.sh" "$out/action.exe" --action "${client_flags[@]}"
cd "$work"
arch=${2:-x64}
probe_flags=(-DWXE_TEST_UI_GUARD)
scope=0
scheduled_type=1
costed=0
remove_tie=0
verify_order=1003
case ${3:-} in
    --scheduled-continue|--scheduled-inputs) scheduled_type=321 ;;
    --scheduled-ignore) scheduled_type=65 ;;
    --scheduled-cost|--scheduled-pair|--scheduled-condition) scheduled_type=65; costed=1 ;;
    --scheduled-condition-tie|--scheduled-condition-odbc|--scheduled-condition-scope|--scheduled-feature-state)
        scheduled_type=65
        costed=1
        remove_tie=1
        if [[ $3 == --scheduled-condition-odbc ]]; then verify_order=1004; fi
        if [[ $3 == --scheduled-condition-scope || $3 == --scheduled-feature-state ]]; then
            scope=1
            verify_order=1005
            probe_flags+=(-DWXE_TEST_SCOPE)
        fi ;;
esac
if [[ ${3:-} == --first-continue || $scheduled_type != 1 ]]; then
    probe_flags+=(-DWXE_TEST_CANCEL_AFTER_SET)
fi
if (( remove_tie )); then
    probe_flags+=(-DWXE_TEST_REMOVE_TIE)
fi
if (( costed )); then
    probe_flags+=(-DWXE_TEST_COSTED)
elif [[ ${3:-} == --scheduled-inputs ]]; then
    probe_flags+=(-DWXE_TEST_INPUTS)
fi
if [[ ${3:-} == --scheduled-private-stop ]]; then
    probe_flags+=(-DWXE_PRIVATE_STOP)
fi
case $arch in
    x64) target=x86_64; machine=i386:x86-64; options=(); suffix=''; get='' ;;
    x86) target=i686; machine=i386; suffix=@12; get=@16
         printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >kernel32.def
         printf '%s\n' 'LIBRARY msi.dll' EXPORTS 'MsiCloseHandle@4 @8 NONAME' \
             'MsiDoActionA@8 @33 NONAME' 'MsiDoActionW@8 @34 NONAME' \
             'MsiGetPropertyW@16 @74 NONAME' 'MsiOpenPackageW@8 @94 NONAME' \
             'MsiSetPropertyW@12 @145 NONAME' >client.def
         for lib in kernel32 client; do
             llvm-dlltool -m i386 -k -d "$lib.def" -l "$lib.lib"
         done
         clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
             -Wall -Wextra -Werror "${client_flags[@]}" -c "$src/windows_msi_action.c" -o client.obj
         lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
             /out:"$out/action32.exe" client.obj kernel32.lib client.lib
         options=('/export:SetFlag=_SetFlag@4' '/export:CancelAction=_CancelAction@4' '/export:RequireFlag=_RequireFlag@4') ;;
    *) exit 2 ;;
esac
if [[ ${3:-} == --scheduled-pair ]]; then
    probe_flags+=(-DWXE_TEST_PAIR)
    if [[ $arch == x86 ]]; then options+=('/export:AdvanceFlag=_AdvanceFlag@4'); fi
fi
printf '%s\n' 'LIBRARY msi.dll' EXPORTS "MsiSetPropertyW$suffix @145 NONAME" \
    "MsiGetPropertyW$get @74 NONAME" > msi.def
printf '%s\n' "MsiSetExternalUIRecord$get" >> msi.def
llvm-dlltool -m "$machine" -k -d msi.def -l msi.lib
clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror "${probe_flags[@]}" -c "$src/windows_msi_action_dll.c" -o probe.obj
lld-link /machine:"$arch" /nodefaultlib /dll /noentry /out:probe.dll "${options[@]}" probe.obj msi.lib
cp "$src/windows_msi_action.wxs" probe.wxs
if [[ ${3:-} == --privilege ]]; then
    sed -i 's/Seed must equal three/Requires Privileged/; s/>Seed = 3</>Privileged</' probe.wxs
fi
wixl -a x64 -o "$out/probe.msi" probe.wxs

# Retain the ordinary client checks for the FirstSequence variants.
if [[ ${3:-} == --first-sequence || ${3:-} == --first-continue ]]; then
    msiinfo export "$out/probe.msi" CustomAction >original.idt
    if [[ $3 == --first-sequence ]]; then
        sed $'s/^SetFolder\t51\t/SetFolder\t307\t/' original.idt >CustomAction.idt
        grep -q $'^SetFolder\t307\t' CustomAction.idt
    else
        sed $'s/^SetFlag\t1\t/SetFlag\t321\t/' original.idt >CustomAction.idt
        grep -q $'^SetFlag\t321\t' CustomAction.idt
    fi
    msibuild "$out/probe.msi" -i CustomAction.idt
fi

if [[ ${3:-} == --scheduled || ${3:-} == --scheduled-launch ||
      ${3:-} == --scheduled-stop || ${3:-} == --scheduled-private-stop || ${3:-} == --scheduled-product || $scheduled_type != 1 ]]; then
    client_flags=(-DWXE_SCHEDULED)
    if (( scope )); then client_flags+=(-DWXE_TEST_SCOPE); fi
    if [[ $3 == --scheduled-launch ]]; then
        client_flags+=(-DWXE_SCHEDULED_LAUNCH)
        printf 'Condition\tDescription\r\ns255\tl255\r\nLaunchCondition\tCondition\r\nNOT BLOCK_LAUNCH AND NOT Flag\tLaunch blocked\r\n' >LaunchCondition.idt
    elif [[ $3 == --scheduled-private-stop ]]; then
        client_flags+=(-DWXE_PRIVATE_STOP)
    elif [[ $3 == --scheduled-stop ]]; then
        client_flags+=(-DWXE_SCHEDULED_STOP)
    elif [[ $3 == --scheduled-product ]]; then
        client_flags+=(-DWXE_SCHEDULED_PRODUCT)
    fi
    verify_condition=
    if [[ $3 == --scheduled-condition || $remove_tie == 1 ]]; then
        client_flags+=(-DWXE_SCHEDULED_CONDITION)
        if (( remove_tie )); then
            client_flags+=(-DWXE_TEST_REMOVE_TIE)
        fi
        verify_condition='Flag = 7 AND NOT SKIP_VERIFY'
    fi
    printf 'core\n' >hello.txt
    printf 'optional\n' >second.txt
    printf 'shared\n' >shared.txt
    if (( costed )); then
        client_flags+=(-DWXE_TEST_COSTED)
        # Default 495 bytes, ALL 1007. Counting Shared twice would give 1497.
        truncate -s 512 second.txt
        truncate -s 490 shared.txt
    fi
    for last in RequireFlag CancelAction; do
        sed '/<Media /a\
    <Property Id="Seed" Value="3"/>\
    <Binary Id="Probe" SourceFile="probe.dll"/>\
    <CustomAction Id="SetFlag" BinaryKey="Probe" DllEntry="SetFlag"/>\
    <CustomAction Id="Verify" BinaryKey="Probe" DllEntry="'"$last"'"/>
' "$src/windows_msi_features.wxs" >scheduled.wxs
        if (( scope )); then
            sed -i '/<Property Id="Seed"/a\    <Property Id="ALLUSERS" Value="1"/>' scheduled.wxs
        fi
        wixl -o "$out/$last.msi" scheduled.wxs
        msiinfo export "$out/$last.msi" InstallExecuteSequence >InstallExecuteSequence.idt
        if [[ $3 == --scheduled-launch ]]; then
            sed -i $'/^LaunchConditions\t/d' InstallExecuteSequence.idt
            printf 'LaunchConditions\t\t30\r\n' >>InstallExecuteSequence.idt
            msibuild "$out/$last.msi" -i LaunchCondition.idt
        fi
        if [[ $3 == --scheduled-inputs ]]; then
            printf 'AInput\t\t31\r\nBInput\t\t31\r\n' >>InstallExecuteSequence.idt
        fi
        if (( costed )); then
            grep -Eq $'^CostFinalize\t\t1000\r?$' InstallExecuteSequence.idt
            printf 'SetFlag\t\t1002\r\n' >>InstallExecuteSequence.idt
            if (( scope )); then
                msiinfo export "$out/$last.msi" Property >Property.idt
                grep -Eq $'^ALLUSERS\t1\r?$' Property.idt
                printf 'SetScope\tNot Installed And Privileged\t1003\r\n' >>InstallExecuteSequence.idt
            fi
            if [[ $3 == --scheduled-condition-odbc || $scope == 1 ]]; then
                sed -i $'/^SetODBCFolders\t/d' InstallExecuteSequence.idt
                printf 'SetODBCFolders\t\t%s\r\n' "$((verify_order - 1))" >>InstallExecuteSequence.idt
            fi
            printf 'Verify\t%s\t%s\r\n' "$verify_condition" "$verify_order" >>InstallExecuteSequence.idt
        else
            printf 'SetFlag\t1\t31\r\n' >>InstallExecuteSequence.idt
        fi
        if [[ $3 == --scheduled-stop || $3 == --scheduled-private-stop ]]; then
            stop_condition='Flag = 7 AND BLOCK_ACTION'
            if [[ $3 == --scheduled-private-stop ]]; then stop_condition=PrivateStop; fi
            printf 'StopIfSet\t%s\t32\r\nVerify\t\t33\r\n' "$stop_condition" >>InstallExecuteSequence.idt
            msiinfo export "$out/$last.msi" CustomAction >CustomAction.idt
            printf 'StopIfSet\t19\t\tAction blocked\t\r\n' >>CustomAction.idt
            msibuild "$out/$last.msi" -i CustomAction.idt
        elif [[ $3 == --scheduled-product ]]; then
            sed -i $'/^ValidateProductID\t/d' InstallExecuteSequence.idt
            printf 'ValidateProductID\t\t32\r\nVerify\t\t33\r\n' >>InstallExecuteSequence.idt
        elif (( !costed )); then
            printf 'Verify\t\t32\r\n' >>InstallExecuteSequence.idt
        fi
        if [[ $scheduled_type != 1 ]]; then
            msiinfo export "$out/$last.msi" CustomAction >original.idt
            head -n 3 original.idt >CustomAction.idt
            if [[ $3 == --scheduled-inputs ]]; then
                printf 'AInput\t51\tSystemFolder.11111111_1111_1111_1111_111111111111\t[SystemFolder]\t\r\n' >>CustomAction.idt
                printf 'BInput\t51\tSystem64Folder.22222222_2222_2222_2222_222222222222\t[System64Folder]\t\r\n' >>CustomAction.idt
            fi
            sed $'1,3d;s/^SetFlag\t1\t/SetFlag\t'"$scheduled_type"$'\t/' original.idt >>CustomAction.idt
            grep -q $'^SetFlag\t'"$scheduled_type"$'\t' CustomAction.idt
            if [[ $3 == --scheduled-pair ]]; then
                printf 'AdvanceFlag\t65\tProbe\tAdvanceFlag\t\r\n' >>CustomAction.idt
                printf 'AdvanceFlag\t\t1002\r\n' >>InstallExecuteSequence.idt
            fi
            if (( scope )); then
                printf 'SetScope\t307\tALLUSERS\t1\t\r\n' >>CustomAction.idt
            fi
            if (( remove_tie )); then
                printf 'RemoveFlag\t1\tProbe\tCancelAction\t\r\n' >>CustomAction.idt
                printf 'RemoveFlag\tREMOVE="ALL" And Not PATCH\t%s\r\n' "$verify_order" >>InstallExecuteSequence.idt
            fi
            if [[ $3 == --scheduled-feature-state ]]; then
                printf 'RemoveExtra\t1\tProbe\tCancelAction\t\r\n' >>CustomAction.idt
                printf 'RemoveExtra\t&Extra=2 And !Extra=3 And Not PATCH\t1006\r\n' >>InstallExecuteSequence.idt
            fi
            if [[ $3 == --scheduled-continue ]]; then
                # Only SetFlag runs at 31. Running the tied action would cancel the install.
                printf 'Skipped\t0\t31\r\n' >>InstallExecuteSequence.idt
                printf 'Skipped\t1\tProbe\tCancelAction\t\r\n' >>CustomAction.idt
            fi
            if [[ $3 == --scheduled-inputs ]]; then
                # Give the call a fresh key after the inputs in the MSI string pool.
                sed -i $'s/^SetFlag\t/RunInput\t/' CustomAction.idt InstallExecuteSequence.idt
            fi
            msibuild "$out/$last.msi" -i CustomAction.idt
        fi
        msibuild "$out/$last.msi" -i InstallExecuteSequence.idt
        if [[ $3 == --scheduled-inputs ]]; then
            order=$(msiinfo export "$out/$last.msi" InstallExecuteSequence |
                awk -F '\t' '$3 + 0 == 31 {print $1}')
            [[ $order == $'AInput\nBInput\nRunInput' ]]
        elif [[ $3 == --scheduled-pair ]]; then
            # Deliberately opposite to alphabetical order.
            order=$(msiinfo export "$out/$last.msi" InstallExecuteSequence |
                awk -F '\t' '$3 + 0 == 1002 {print $1}')
            [[ $order == $'SetFlag\nAdvanceFlag' ]]
        fi
    done
    bash "$src/build-pe-msi-database.sh" "$out/scheduled.exe" --features "${client_flags[@]}"
fi
if [[ $arch == x64 && ( ${3:-} == --deferred || ${3:-} == --deferred-tie ||
                       ${3:-} == --deferred-feature || ${3:-} == --deferred-feature-tie ) ]]; then
    deferred_flags=(-DWXE_DEFERRED)
    execute_type=3073
    if [[ $3 != --deferred ]]; then
        deferred_flags+=(-DWXE_DEFERRED_MARKERS)
        execute_type=3137
    fi
    no_extra_order=0
    if [[ $3 == --deferred-feature || $3 == --deferred-feature-tie ]]; then
        deferred_flags+=(-DWXE_DEFERRED_FEATURE)
        no_extra_order=6411
        if [[ $3 == --deferred-feature-tie ]]; then no_extra_order=6410; fi
    fi
    if [[ $3 == --deferred-tie || $3 == --deferred-feature-tie ]]; then
        deferred_flags+=(-DWXE_DEFERRED_REMOVE_MARKER)
    fi
    printf 'core\n' >hello.txt
    printf 'optional\n' >second.txt
    printf 'shared\n' >shared.txt
    printf '%s\n' 'MsiGetMode @64 NONAME' 'MsiGetActiveDatabase @49 NONAME' >>msi.def
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS CreateFileW CloseHandle GetFileAttributesW >kernel32.def
    for lib in msi kernel32; do llvm-dlltool -m "$machine" -k -d "$lib.def" -l "$lib.lib"; done
    clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror "${deferred_flags[@]}" -c "$src/windows_msi_action_dll.c" -o probe.obj
    lld-link /machine:x64 /nodefaultlib /dll /noentry /out:probe.dll probe.obj msi.lib kernel32.lib
    sed '/<Media /a\
    <Property Id="Seed" Value="3"/>\
    <Property Id="ExecuteProbe" Value="0"/>\
    <Property Id="UndoProbe" Value="1"/>\
    <Property Id="CommitProbe" Value="2"/>\
    <Binary Id="Probe" SourceFile="probe.dll"/>
' "$src/windows_msi_features.wxs" >script.wxs
    wixl -o "$out/script.msi" script.wxs
    msiinfo export "$out/script.msi" InstallExecuteSequence >InstallExecuteSequence.idt
    printf 'UndoProbe\t\t6401\r\nExecuteProbe\t\t6402\r\n' >>InstallExecuteSequence.idt
    if (( no_extra_order )); then
        feature='(&Extra=3 Or (!Extra=3 And &Extra=-1))'
        printf 'ExtraProbe\t%s And Not REMOVE="ALL"\t6410\r\nNoExtraProbe\tNot %s And Not REMOVE="ALL"\t%s\r\n' "$feature" "$feature" "$no_extra_order" >>InstallExecuteSequence.idt
        printf 'CommitProbe\t\t6412\r\nCancelProbe\tPUBLIC_FLAG=1\t6413\r\n' >>InstallExecuteSequence.idt
    else
        printf 'CommitProbe\t\t6403\r\nCancelProbe\tPUBLIC_FLAG=1\t6404\r\n' >>InstallExecuteSequence.idt
    fi
    printf 'Action\tType\tSource\tTarget\tExtendedType\r\ns72\ti2\tS72\tS255\tI4\r\nCustomAction\tAction\r\n' >CustomAction.idt
    printf 'UndoProbe\t3329\tProbe\tCheckScript\t\r\nExecuteProbe\t%s\tProbe\tCheckScript\t\r\nCommitProbe\t3585\tProbe\tCheckScript\t\r\nCancelProbe\t3073\tProbe\tCancelAction\t\r\n' "$execute_type" >>CustomAction.idt
    if [[ $3 == --deferred-tie ]]; then
        printf 'RemoveProbe\t(&Extra=3 Or (!Extra=3 And &Extra=-1)) And REMOVE="ALL"\t6402\r\n' >>InstallExecuteSequence.idt
    elif (( no_extra_order )); then
        printf 'ExtraProbe\t3137\tProbe\tMarkExtra\t\r\nNoExtraProbe\t3137\tProbe\tMarkNoExtra\t\r\n' >>CustomAction.idt
    fi
    if [[ $3 == --deferred-feature-tie ]]; then
        printf 'RemoveProbe\tSKIP_EXTRA\t6410\r\n' >>InstallExecuteSequence.idt
    fi
    if [[ $3 == --deferred-tie || $3 == --deferred-feature-tie ]]; then
        printf 'RemoveProbe\t3137\tProbe\tMarkRemove\t\r\n' >>CustomAction.idt
    fi
    msibuild "$out/script.msi" -i CustomAction.idt -i InstallExecuteSequence.idt
    bash "$src/build-pe-msi-database.sh" "$out/script.exe" --features "${deferred_flags[@]}"
fi
