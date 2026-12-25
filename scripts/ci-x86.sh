#!/usr/bin/env bash
# Run from the repository root.
set -euo pipefail
. scripts/toolchain_env.sh
version=$(python3 scripts/version.py)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
if [[ ${GITHUB_REF_TYPE:-} == tag && ${GITHUB_REF_NAME:-} != "v$version" ]]; then
    echo "Tag does not match VERSION" >&2
    exit 1
fi
mkdir -p build/ci-tests dist
for file in apps/installer/src/progress.rs tests/installer_upgrade.rs tests/storage/update_esp.rs tests/{compositor_pixels,window_stacking,title_actions,anyui_controls,anyui_modal,anyui_damage,anyui_transition,popup_layout,scroll_glide,conf_text,menu_layout,boot_screen,graphics/render_alpha,avm_manager,desktop_components,desktop_files,system_update,init_retire_asl}.rs \
            tests/{run_queue,cascade_exit,thread_cleanup,event_bus,named_pipes,anyui_queue,compositor_damage,display_transfer,sysinfo,network/ethernet_dma}.rs tests/network/tcp_stream.rs \
            tests/compat/{exfat_timestamps,linux_maps,store,xz_stream,virpipe,x11_protocol,linux_glx_transform,windows_codepage,windows_filename,windows_pe,windows_relocations,windows_api_set}.rs \
            drivers/storage/ide/prd.rs tests/drivers/{ps2,ps2_led,aml_pci,lpss,xhci_legacy,notebook,intel_wlan,quz_mac,pci_missing,amd_pad}.rs tests/intel_vtd.rs tests/graphics/{amd,gpu_boot,amd_vcn,nvidia_gsp,video_queues}.rs \
            tests/power/ec.rs \
            system/utilities/taskmanager/tests/metrics.rs bin/avm/src/profile.rs kernel/src/fs/exfat/overwrite.rs \
            libs/libgpu_abi/src/lib.rs; do
    binary="build/ci-tests/$(basename "$file" .rs)"
    ANYOS_VERSION="$version" rustc --edition 2021 -Awarnings --test -O "$file" -o "$binary"
    "$binary"
done
iasl -p build/ci-tests/touchpad tests/drivers/touchpad.asl
rustc --edition 2021 -Awarnings --test -O tests/drivers/i2c_hid.rs -o build/ci-tests/i2c_hid
TOUCHPAD_AML=build/ci-tests/touchpad.aml build/ci-tests/i2c_hid
rustc --edition 2021 -Awarnings --test -O tests/drivers/gpio_touchpad.rs -o build/ci-tests/gpio_touchpad
build/ci-tests/gpio_touchpad
iasl -p build/ci-tests/touchpad_dynamic_dsdt tests/drivers/touchpad_dynamic_dsdt.asl
iasl -p build/ci-tests/touchpad_amd tests/drivers/touchpad_amd.asl
iasl -p build/ci-tests/touchpad_dynamic_ssdt tests/drivers/touchpad_dynamic_ssdt.asl
iasl -p build/ci-tests/ax201_board tests/drivers/ax201_board.asl
cc -std=c11 -O2 -DUACPI_REDUCED_HARDWARE -Ithird_party/uacpi/include \
    tests/drivers/ax201_board.c third_party/uacpi/source/*.c -o build/ci-tests/touchpad_aml
build/ci-tests/touchpad_aml build/ci-tests/ax201_board.aml build/ci-tests/touchpad_dynamic_dsdt.aml build/ci-tests/touchpad_dynamic_ssdt.aml build/ci-tests/touchpad_amd.aml
iasl -p build/ci-tests/events tests/power/events.asl
cc -std=gnu11 -O2 -Ithird_party/uacpi/include tests/power/events.c third_party/uacpi/source/*.c -o build/ci-tests/events
build/ci-tests/events build/ci-tests/events.aml
rustc --edition 2021 -Awarnings --test -O drivers/gpu/intel/backlight.rs -o build/ci-tests/backlight
build/ci-tests/backlight
cargo test --locked --target x86_64-unknown-linux-gnu -p liblxecore --features host --lib
nasm -f elf64 libs/libwxecore/msvcrt.asm -o build/ci-tests/msvcrt.o
cc -O2 -Wl,-z,noexecstack tests/compat/windows_crt.c build/ci-tests/msvcrt.o -o build/ci-tests/windows_crt
build/ci-tests/windows_crt
cargo test --locked --target x86_64-unknown-linux-gnu -p libavm -p avm --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libvolume --lib -- --include-ignored
cargo test --locked --target x86_64-unknown-linux-gnu -p libami --features host --lib
# Keep public media minimal until the matching source bundle is published.
cmake -S . -B build -G Ninja -DANYOS_ISO_LXE_BASE=OFF -DANYOS_VERSION="$version" -DANYOS_USERS_CONF="$PWD/config/release-users.conf"
cmake --build build --parallel "${ANYOS_JOBS:-4}" --target iso image bios-image
# A missing tool only makes CMake leave a part out. Releases need them all.
for part in share/wxe/d3d9.dll share/wxe/d3d11.dll share/wxe/d3d12.dll share/wxe/opengl32.dll mxe/bin/mxe-host axe/SHA256SUMS Drivers/modules/amdgpu.mod; do
    test -s "build/sysroot/System/$part" || { echo "The system lacks $part" >&2; exit 1; }
done
python3 tests/compat/ntfs_resize_bridge.py build/sysroot/System/libexec/ntfsresize-bridge
font_header=$(find build/user-target -path '*/libwxecore*/out/font.h' -print -quit)
test -s "$font_header"
# The host probe includes Win32 sources with 16-bit wide string literals.
cc -fshort-wchar -fwrapv -O2 -Wall -Wextra -I"$(dirname "$font_header")" tests/compat/windows_gdi.c -o build/ci-tests/windows_gdi
build/ci-tests/windows_gdi
xorriso -indev build/anyos.iso -report_el_torito plain 2>&1 | tee build/ci-tests/boot.log
for firmware in BIOS UEFI; do
    grep -Eq "El Torito boot img .* $firmware +y +none" build/ci-tests/boot.log
done
python3 tests/compat/check_installer_iso.py build/anyos.iso
python3 tests/compat/check_upgrade_iso.py build/anyos.iso
# Check the actual release medium even when the working sysroot has extra users.
accounts=$(mktemp -d)
trap 'chmod -R u+w "$accounts" && rm -rf "$accounts"' EXIT
xorriso -osirrox on -indev build/anyos.iso -extract /SYSTEM/USERS "$accounts/db" -extract /USERS "$accounts/homes"
cmp "$accounts/db/PASSWD" build/iso-accounts/System/users/passwd
cmp "$accounts/db/GROUP" build/iso-accounts/System/users/group
test "$(cut -d: -f1 "$accounts/db/PASSWD")" = root
test -z "$(find "$accounts/homes" -mindepth 1 -print -quit)"
rm -f build/ci-tests/krnl64
xorriso -osirrox on -indev build/anyos.iso -extract /SYSTEM/KRNL64 build/ci-tests/krnl64
bash scripts/export-store.sh dist/store "$version"
tar -czf "dist/store-v$version.tar.gz" -C dist/store "v$version"
python3 scripts/pack_update.py build/sysroot build/ci-tests/krnl64 dist "$version"
cp build/anyos.iso dist/anyos-x86_64.iso
for image in anyos anyos-uefi; do
    zstd -q -f -T2 -3 "build/$image.img" -o "dist/$image.img.zst"
    zstd -t "dist/$image.img.zst"
done
(cd dist && sha256sum ./*.iso ./*.img.zst ./*.manifest ./*.payload ./*.tar.gz >SHA256SUMS && sha256sum -c SHA256SUMS)
