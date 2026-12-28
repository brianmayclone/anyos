#!/usr/bin/env bash
# The tests that run on the build computer, without building anyOS.
# Run from the repository root after scripts/setup_toolchain.sh --install --tests.
set -euo pipefail
. scripts/toolchain_env.sh
# Tests only compile some of the programs. On GitHub another job does this.
[[ -n ${GITHUB_ACTIONS:-} ]] || bash scripts/ci-compile.sh
version=$(python3 scripts/version.py)
mkdir -p build/ci-tests
failed=()
for file in apps/installer/src/progress.rs system/daemons/displayd/src/density.rs tests/installer_upgrade.rs tests/storage/update_esp.rs tests/{compositor_pixels,window_stacking,title_actions,anyui_controls,anyui_menu,anyui_modal,anyui_damage,anyui_transition,popup_layout,scroll_glide,conf_text,menu_layout,boot_screen,graphics/render_alpha,media/sound,audio/mixer,avm_manager,desktop_components,desktop_files,system_update,update_power,shell_words,init_retire_asl}.rs \
            tests/{file_ops,stdlib_mem,translations,libdb_power,run_queue,cascade_exit,thread_cleanup,event_bus,named_pipes,anyui_queue,compositor_damage,display_transfer,sysinfo,network/ethernet_dma}.rs tests/network/tcp_stream.rs tests/browser/{page_numbers,mailboxes,places,image_size}.rs \
            tests/compat/{exfat_timestamps,linux_maps,store,xz_stream,virpipe,x11_protocol,x11_clipboard,linux_glx_transform,windows_codepage,windows_filename,windows_pe,windows_relocations,windows_api_set}.rs \
            drivers/storage/ide/prd.rs tests/drivers/{ps2,ps2_led,aml_pci,lpss,xhci_legacy,xhci_switch,ehci,usb_sockets,notebook,intel_wlan,quz_mac,pci_missing,amd_pad}.rs tests/intel_vtd.rs tests/graphics/{amd,gpu_boot,amd_vcn,nvidia_gsp,video_queues}.rs \
            tests/graphics/{service,lxe_venus,venus_aperture,venus_queue,virgl_commands,routing,gpu_contexts,gpu_shaders,gpu_subimages,gpu_surface}.rs \
            tests/graphics/{gl_framebuffer,gl_targets,gl_shadow_size,shader_execution,shader_jit,spirv_shaders,nvidia_encode,nvidia_gp108,video_clock,motion,glassy_native,png_gray}.rs \
            tests/drivers/{atheros,displayport,elf_module,hda_pci,hda_route,i219,i2c_sleep,intel_aux,intel_cavs,intel_pmt,iwl_reconnect,mouse_queue,nvidia_names,permit,platform,realtek}.rs \
            tests/drivers/{rts522a,smsc95xx,synaptics,synaptics_xhci,trial,uas,usb4_dp,usb4_nhi,usb_classes,visit}.rs \
            tests/power/ec.rs tests/fat_volume.rs tests/permdialog.rs tests/windows_{program_check,file_types}.rs tests/security/protected_paths.rs \
            system/utilities/taskmanager/tests/metrics.rs bin/axe/src/session/characters.rs tests/avm_profile.rs kernel/src/fs/exfat/overwrite.rs kernel/src/drivers/framebuffer/owner.rs \
            libs/libgpu_abi/src/lib.rs libs/libdevices/src/model.rs libs/libzip_client/src/names.rs tests/tar_options.rs; do
    binary="build/ci-tests/$(basename "$file" .rs)"
    # Go on after a failure, so that one run names them all.
    if ! ANYOS_VERSION="$version" rustc --edition 2021 -Awarnings --test -O "$file" -o "$binary" || ! "$binary"; then
        failed+=("$file")
    fi
done
if [ ${#failed[@]} -ne 0 ]; then
    printf 'Failed: %s\n' "${failed[@]}" >&2
    exit 1
fi
# The compiler may move memory accesses across an instruction with `nomem`.
if grep -rnE 'asm!\("([^"]*popfq?|sti|cli|hlt|out d|in [ae])[^;]*nomem' --include=*.rs kernel/src drivers | grep -v arm64; then
    echo 'Interrupts and ports must not say nomem' >&2
    exit 1
fi
rustc --edition 2021 -Awarnings --test -O --cfg 'feature="ps2-synaptics"' tests/drivers/ps2.rs -o build/ci-tests/ps2_synaptics
build/ci-tests/ps2_synaptics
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
rustc --edition 2021 -Awarnings --crate-type rlib -O libs/libregex/src/lib.rs -o build/ci-tests/liblibregex.rlib
rustc --edition 2021 -Awarnings --test -O --extern libregex=build/ci-tests/liblibregex.rlib tests/grep_pattern.rs -o build/ci-tests/grep_pattern
build/ci-tests/grep_pattern
rustc --edition 2021 -Awarnings --test -O tests/logd_kernel_messages.rs -o build/ci-tests/logd_kernel_messages
build/ci-tests/logd_kernel_messages
cargo test --locked --target x86_64-unknown-linux-gnu -p liblxecore --features host --lib
nasm -f elf64 libs/libwxecore/msvcrt.asm -o build/ci-tests/msvcrt.o
cc -O2 -Wl,-z,noexecstack tests/compat/windows_crt.c build/ci-tests/msvcrt.o -o build/ci-tests/windows_crt
build/ci-tests/windows_crt
cc -O2 -fno-builtin -w -DWXE64 -Wl,-z,noexecstack tests/compat/memory_blocks_host.c build/ci-tests/msvcrt.o -o build/ci-tests/memory_blocks
build/ci-tests/memory_blocks
cc -O2 -Wall -Wextra tests/compat/layer_pixels_host.c -o build/ci-tests/layer_pixels
build/ci-tests/layer_pixels
# With the PulseAudio library, if the computer has it.
python3 tests/audio/lxe_sound.py
cc -O2 -Wall -Wextra tests/audio/wasapi_capture_host.c -o build/ci-tests/wasapi_capture
build/ci-tests/wasapi_capture
python3 tests/compat/serial_log_test.py
cargo test --locked --target x86_64-unknown-linux-gnu -p libavm -p avm --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libvolume -p libopen --lib -- --include-ignored
cargo test --locked --target x86_64-unknown-linux-gnu -p libmachine -p libwasm -p libwebwire --features libmachine/host,libwasm/host
cargo test --locked --target x86_64-unknown-linux-gnu --manifest-path libs/libphysics/Cargo.toml --target-dir build/ci-tests/libphysics --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libterminal --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libshellcommon --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p anyos_std --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libami --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libwxeui --lib
python3 tests/anycode_git_sign_in.py
python3 -B tests/anycode_app_sources.py
python3 tests/prebuilt.py
python3 -B scripts/team/test_team.py
python3 tests/lab/rented.py
python3 tests/compat/test_hardware_tests.py
python3 tests/axe/start_image.py
python3 tests/build_rules.py
python3 tests/source_structure.py
python3 tests/private_data.py
python3 tests/wxe_dll_lists.py
python3 tests/assist/closed.py
python3 tests/place_dll.py
python3 tests/build_wiki.py
# Remote Driver Assistance: protocol, and both sides over a relay on this computer.
tests/assist/protocol.sh
