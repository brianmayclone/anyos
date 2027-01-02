#!/usr/bin/env bash
# The tests that run on the build computer, without building anyOS.
# Run from the repository root after scripts/setup_toolchain.sh --install --tests.
set -euo pipefail
. scripts/toolchain_env.sh
# Tests only compile some of the programs. On GitHub another job does this.
[[ -n ${GITHUB_ACTIONS:-} ]] || bash scripts/ci-compile.sh
version=$(python3 scripts/version.py)
mkdir -p build/ci-tests
cc -std=gnu11 -ffreestanding -O2 tests/drivers/linux_base.c -o build/ci-tests/linux_base
build/ci-tests/linux_base
failed=()
# Tests inside the sources. Those in tests/ are found by themselves.
for file in \
    apps/anymail/tests/host/lib.rs \
    libs/libwindrivers/src/{catalog,wifi_trial}.rs apps/installer/src/progress.rs system/daemons/displayd/src/density.rs drivers/storage/ide/prd.rs \
    system/utilities/taskmanager/tests/metrics.rs bin/axe/src/session/characters.rs \
    kernel/src/fs/exfat/overwrite.rs kernel/src/drivers/framebuffer/owner.rs libs/libgpu_abi/src/lib.rs libs/libuserdirs/src/lib.rs \
    libs/libdevices/src/{model,names}.rs kernel/src/drivers/{pci_served,pci_size}.rs kernel/src/arch/x86/acpi_pm/consumption.rs libs/libzip_client/src/names.rs libs/libpixel/src/lib.rs; do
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
python3 tests/host_rust.py
# The compiler may move memory accesses across an instruction with `nomem`.
if grep -rnE 'asm!\("([^"]*popfq?|sti|cli|hlt|out d|in [ae])[^;]*nomem' --include=*.rs kernel/src drivers | grep -v arm64; then
    echo 'Interrupts and ports must not say nomem' >&2
    exit 1
fi
rustc --edition 2021 -Awarnings --test -O --cfg 'feature="ps2-synaptics"' tests/drivers/ps2.rs -o build/ci-tests/ps2_synaptics
build/ci-tests/ps2_synaptics
iasl -p build/ci-tests/touchpad tests/drivers/touchpad.asl
rustc --edition 2021 -Awarnings --test tests/storage/update_esp.rs -o build/ci-tests/update_esp
build/ci-tests/update_esp
rustc --edition 2021 -Awarnings --test tests/drivers/device_names.rs -o build/ci-tests/device_names
build/ci-tests/device_names
rustc --edition 2021 -Awarnings --test tests/drivers/pci_awake.rs -o build/ci-tests/pci_awake
build/ci-tests/pci_awake
rustc --edition 2021 -Awarnings --test -O -C debug-assertions=on -C overflow-checks=on tests/drivers/nt/wddm_memory.rs -o build/ci-tests/wddm_memory
rustc --edition 2021 -Awarnings --test drivers/nt/wddm/settings/values.rs -o build/ci-tests/wddm_settings
build/ci-tests/wddm_settings
build/ci-tests/wddm_memory
rustc --edition 2021 -Awarnings --test -O -C debug-assertions=on -C overflow-checks=on tests/drivers/nt/wddm_paging.rs -o build/ci-tests/wddm_paging
build/ci-tests/wddm_paging
rustc --edition 2021 -Awarnings --test -O -C debug-assertions=on -C overflow-checks=on tests/drivers/nt/wddm_schedule.rs -o build/ci-tests/wddm_schedule
build/ci-tests/wddm_schedule
# Exceptions of a driver, with a real image
if command -v clang lld-link llvm-dlltool >/dev/null; then
    bash tests/drivers/nt/build.sh build/ci-tests/nt_drivers
    rustc --edition 2021 -Awarnings --test -O tests/drivers/nt/seh.rs -o build/ci-tests/nt_seh
    NT_SEH=build/ci-tests/nt_drivers/seh.sys build/ci-tests/nt_seh
else
    echo "NOT RUN: exceptions of a driver, which needs clang and lld-link"
fi
for name in registers access asked wddm wddm_process trace monitor_modes wddm_events wddm_relations wddm_threads wddm_stack wddm_forward wddm_keys vidpn rtl firmware callbacks registerlist cardlists wddm_dpc etw wddm_unload wddm_handles; do
    rustc --edition 2021 -Awarnings --test -O "tests/drivers/nt/$name.rs" -o "build/ci-tests/nt_$name"
    "build/ci-tests/nt_$name"
done
rustc --edition 2021 -Awarnings --test tests/drivers/nt/wddm_full.rs -o build/ci-tests/wddm_full
build/ci-tests/wddm_full
rustc --edition 2021 -Awarnings --test -O -C debug-assertions=on -C overflow-checks=on tests/drivers/nt/wddm_work.rs -o build/ci-tests/wddm_work
build/ci-tests/wddm_work
rustc --edition 2021 -Awarnings --test tests/drivers/nt/wddm_user.rs -o build/ci-tests/wddm_user
build/ci-tests/wddm_user
rustc --edition 2021 -Awarnings --test tests/drivers/nt/wddm_methods.rs -o build/ci-tests/wddm_methods
build/ci-tests/wddm_methods
rustc --edition 2021 -Awarnings --test tests/drivers/nt/wddm_render.rs -o build/ci-tests/wddm_render
build/ci-tests/wddm_render
for test in device_state system wddm_processors wddm_registry wddm_work_item wmi; do
    rustc --edition 2021 -Awarnings --test "tests/drivers/nt/$test.rs" -o "build/ci-tests/nt_$test"
    "build/ci-tests/nt_$test"
done
# That test takes its packages from what is there already.
cargo fetch --locked
bash tests/drivers/nt/cng.sh
python3 tests/drivers/nt/test_card_name.py
python3 tests/drivers/nt/test_needs.py
python3 tests/drivers/nt/test_card_stop.py
python3 tests/drivers/nt/test_card_end.py
python3 tests/drivers/nt/test_card_show.py
python3 tests/drivers/nt/test_vfct.py
python3 tests/drivers/test_amd_interrupts.py
python3 tests/drivers/nt/test_card_over.py
python3 tests/drivers/nt/test_prepared_disk.py
python3 tests/drivers/nt/test_card_model.py
clang -fshort-wchar -fdeclspec -fms-extensions -Wall -Wextra -Werror -Wno-ignored-attributes \
    tests/compat/display_registry.c -o build/ci-tests/display_registry
build/ci-tests/display_registry
clang -fshort-wchar -fdeclspec -fms-extensions -Wall -Wextra -Werror -Wno-ignored-attributes \
    tests/compat/display_names.c -o build/ci-tests/display_names
build/ci-tests/display_names
cc -O2 -fno-strict-aliasing -w -c tests/drivers/nt/gpusim.c -o build/ci-tests/gpusim.o
rustc --edition 2021 -Awarnings --test -O -C debug-assertions=on -C overflow-checks=on -C link-arg=build/ci-tests/gpusim.o tests/drivers/nt/wddm_driver.rs -o build/ci-tests/wddm_driver
# In this order: the model of the card keeps what the test with two programs leaves, and the
# larger one then finds a lost card.
build/ci-tests/wddm_driver --test-threads=1
python3 tests/drivers/nt/pci_reset.py
rustc --edition 2021 -Awarnings --test tests/drivers/nt/firmware_boot.rs -o build/ci-tests/firmware_boot
build/ci-tests/firmware_boot
rustc --edition 2021 -Awarnings --test -O tests/drivers/i2c_hid.rs -o build/ci-tests/i2c_hid
TOUCHPAD_AML=build/ci-tests/touchpad.aml build/ci-tests/i2c_hid
rustc --edition 2021 --test -O tests/drivers/i2c_sleep.rs -o build/ci-tests/i2c_sleep
build/ci-tests/i2c_sleep
iasl -p build/ci-tests/touchpad_dynamic_dsdt tests/drivers/touchpad_dynamic_dsdt.asl
iasl -p build/ci-tests/touchpad_amd tests/drivers/touchpad_amd.asl
iasl -p build/ci-tests/i2c_several_ssdt tests/drivers/i2c_several_ssdt.asl
iasl -p build/ci-tests/i2c_limit tests/drivers/i2c_limit.asl
iasl -p build/ci-tests/elan_i2c tests/drivers/elan_i2c.asl
iasl -p build/ci-tests/touchpad_dynamic_ssdt tests/drivers/touchpad_dynamic_ssdt.asl
iasl -p build/ci-tests/ax201_board tests/drivers/ax201_board.asl
cc -std=c11 -O2 -DUACPI_REDUCED_HARDWARE -Ithird_party/uacpi/include \
    tests/drivers/ax201_board.c third_party/uacpi/source/*.c -o build/ci-tests/touchpad_aml
build/ci-tests/touchpad_aml build/ci-tests/ax201_board.aml build/ci-tests/touchpad_dynamic_dsdt.aml build/ci-tests/touchpad_dynamic_ssdt.aml build/ci-tests/touchpad_amd.aml build/ci-tests/i2c_several_ssdt.aml build/ci-tests/i2c_limit.aml build/ci-tests/elan_i2c.aml
rustc --edition 2021 --test tests/power/listed.rs -o build/ci-tests/listed
build/ci-tests/listed
rustc --edition 2021 --test tests/power/wakeups.rs -o build/ci-tests/wakeups
build/ci-tests/wakeups
iasl -p build/ci-tests/control tests/power/control.asl
cc -std=gnu11 -O2 -DUACPI_REDUCED_HARDWARE -Ithird_party/uacpi/include tests/power/control.c third_party/uacpi/source/*.c -o build/ci-tests/control
build/ci-tests/control build/ci-tests/control.aml
iasl -p build/ci-tests/events tests/power/events.asl
cc -std=gnu11 -O2 -DUACPI_GPE_OBSERVER=anyos_event_source -Ithird_party/uacpi/include tests/power/events.c third_party/uacpi/source/*.c -o build/ci-tests/events
build/ci-tests/events build/ci-tests/events.aml
iasl -p build/ci-tests/wmi tests/power/wmi.asl
cc -std=gnu11 -O2 -DUACPI_GPE_OBSERVER=anyos_event_source -Ithird_party/uacpi/include tests/power/wmi.c third_party/uacpi/source/*.c -o build/ci-tests/wmi
build/ci-tests/wmi build/ci-tests/wmi.aml
iasl -p build/ci-tests/graphics_methods tests/power/graphics.asl
cc -std=gnu11 -O2 -DUACPI_GPE_OBSERVER=anyos_event_source -Ithird_party/uacpi/include tests/power/graphics.c third_party/uacpi/source/*.c -o build/ci-tests/graphics_methods
build/ci-tests/graphics_methods build/ci-tests/graphics_methods.aml
iasl -p build/ci-tests/vendor tests/power/vendor.asl
cc -std=gnu11 -O2 -DUACPI_GPE_OBSERVER=anyos_event_source -Ithird_party/uacpi/include tests/power/vendor.c third_party/uacpi/source/*.c -o build/ci-tests/vendor
build/ci-tests/vendor build/ci-tests/vendor.aml
iasl -p build/ci-tests/ideapad tests/power/ideapad.asl
cc -std=gnu11 -O2 -DUACPI_GPE_OBSERVER=anyos_event_source -Ithird_party/uacpi/include tests/power/ideapad.c third_party/uacpi/source/*.c -o build/ci-tests/ideapad
build/ci-tests/ideapad build/ci-tests/ideapad.aml
rustc --edition 2021 -Awarnings --test -O drivers/gpu/intel/backlight.rs -o build/ci-tests/backlight
build/ci-tests/backlight
cargo test --locked --target x86_64-unknown-linux-gnu -p liblxecore --features host --lib
nasm -f elf64 libs/libwxecore/msvcrt.asm -o build/ci-tests/msvcrt.o
cc -O2 -Wl,-z,noexecstack tests/compat/windows_crt.c build/ci-tests/msvcrt.o -o build/ci-tests/windows_crt
build/ci-tests/windows_crt
cc -O2 -fno-builtin -w -DWXE64 -Wl,-z,noexecstack tests/compat/memory_blocks_host.c build/ci-tests/msvcrt.o -o build/ci-tests/memory_blocks
build/ci-tests/memory_blocks
cc -O2 -Wall -Wextra tests/compat/layer_pixels_host.c -o build/ci-tests/layer_pixels
build/ci-tests/layer_pixels
cc -O2 -Wall -Wextra -fshort-wchar tests/compat/msi_shared_value_host.c -o build/ci-tests/msi_shared_value
build/ci-tests/msi_shared_value
cc -O2 -Wall -Wextra tests/compat/pending_moves_host.c -o build/ci-tests/pending_moves
build/ci-tests/pending_moves
cc -O2 -Wall -Wextra -Wno-sign-compare -Wno-unused-function -fshort-wchar tests/compat/device_interfaces_host.c -o build/ci-tests/device_interfaces
build/ci-tests/device_interfaces
# With the PulseAudio library, if the computer has it.
python3 tests/audio/lxe_sound.py
if command -v pkg-config >/dev/null && pkg-config --exists xcb; then
    python3 tests/compat/lxe_installer.py
fi
cc -O2 -Wall -Wextra tests/audio/wasapi_capture_host.c -o build/ci-tests/wasapi_capture
build/ci-tests/wasapi_capture
python3 tests/compat/serial_log_test.py
python3 tests/compat/test_serial_exit.py
python3 tests/compat/test_command_spawn.py
python3 tests/compat/test_command_history.py
cargo test --locked --target x86_64-unknown-linux-gnu -p libavm -p avm --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libaxe -p libuserdirs -p libusermove --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libvolume -p libopen --lib -- --include-ignored
cargo test --locked --target x86_64-unknown-linux-gnu -p libmachine -p libwasm -p libwebwire --features libmachine/host,libwasm/host
cargo test --locked --target x86_64-unknown-linux-gnu --manifest-path libs/libphysics/Cargo.toml --target-dir build/ci-tests/libphysics --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libdocument -p libslides -p libpptx -p librtf -p librtfdoc -p libhtmldoc --release
cargo test --locked --target x86_64-unknown-linux-gnu -p libterminal --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libshellcommon --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p anyos_std --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libami --features host --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libwxeui --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libpdf -p libpdfedit --features libpdf/host,libpdfedit/host
cargo test --locked --target x86_64-unknown-linux-gnu -p libpages --no-default-features --features host
cargo test --locked --target x86_64-unknown-linux-gnu -p libpdfpages --features host
cargo test --locked --target x86_64-unknown-linux-gnu -p libsyslog --lib
cargo test --locked --target x86_64-unknown-linux-gnu -p libopc -p libole -p libdocx -p libodt -p libmsdoc -p libiwork
cargo test --locked --target x86_64-unknown-linux-gnu -p libopc -p libole -p libcsv -p libxlsx -p libods -p libxls -p libnumbers
cargo test --locked --target x86_64-unknown-linux-gnu -p libsheet -p libnumfmt -p libchart -p libsheetview
tests/studio.sh
python3 tests/anycode_git_sign_in.py
python3 -B tests/anycode_app_sources.py
python3 tests/prebuilt.py
python3 -B scripts/team/test_team.py
python3 tests/lab/rented.py
python3 tests/compat/test_hardware_tests.py
python3 tests/axe/start_image.py
python3 tests/axe/codecs.py
python3 tests/axe/private_build.py
python3 tests/build_rules.py
python3 tests/update_kernel_size.py
python3 tests/source_structure.py
python3 tests/private_data.py
python3 tests/wxe_dll_lists.py
python3 tests/licenses.py
python3 tests/drivers/i915_firmware.py
python3 tests/drivers/intel_translation_test.py
python3 tests/drivers/intel_guc_test.py
python3 tests/drivers/intel_rect_test.py
python3 tests/drivers/intel_panel_test.py
python3 tests/drivers/nt/test_card_panel.py
python3 tests/drivers/nt/test_output_pattern.py
python3 tests/assist/closed.py
python3 tests/place_dll.py
python3 tests/build_wiki.py
# Remote Driver Assistance: protocol, and both sides over a relay on this computer.
tests/assist/protocol.sh
