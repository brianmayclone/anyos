# ============================================================
# Aggregate Programs Target
# ============================================================
add_custom_target(programs DEPENDS
  ${RUST_USER_BINS}
  ${SYSTEM_BINS}
  ${APP_BINS}
  ${DLL_BINS}
  ${DRIVER_BINS}
  ${NETWORK_FIRMWARE}
  ${SYSROOT_DIR}/.stamp
  ${SELFHOST_SYSROOT_DEPS}
  ${SYSROOT_DIR}/Libraries/system/buildsystem/.stamp
  ${C_TOOLCHAIN_DEPS}
  ${CXX_TOOLCHAIN_DEPS}
  bootloader_sysroot
)

# ============================================================
# 6. Disk Image
# ============================================================
set(MKIMAGE_RESET_FLAG "")
if(ANYOS_RESET)
  set(MKIMAGE_RESET_FLAG "--reset")
endif()

# Generate boot font for bootloader splash screen
set(BOOT_FONT_BIN ${CMAKE_BINARY_DIR}/boot_font.bin)
add_custom_command(
  OUTPUT ${BOOT_FONT_BIN}
  COMMAND ${PYTHON_EXECUTABLE} ${CMAKE_SOURCE_DIR}/tools/generate_boot_font.py ${BOOT_FONT_BIN}
  DEPENDS ${CMAKE_SOURCE_DIR}/tools/generate_boot_font.py
  COMMENT "Generating boot font (8x16 bitmap)"
)

# Boot assets
set(BOOT_CFG ${CMAKE_SOURCE_DIR}/sysroot/boot/boot.cfg)
set(BOOT_LOGO ${CMAKE_SOURCE_DIR}/kernel/src/graphics/boot_logo.bin)

# A small anyOS with this kernel, in which AVM runs drivers under development
if(NOT ANYOS_ARCH STREQUAL "arm64")
  set(DRIVER_TEST_SYSTEM "${SYSROOT_DIR}/System/share/avm/driver-test.img.gz")
  set(_test "${CMAKE_BINARY_DIR}/driver-test")
  file(MAKE_DIRECTORY "${_test}/root/System/etc" "${_test}/root/System/bin" "${SYSROOT_DIR}/System/share/avm")
  file(WRITE "${_test}/boot.cfg" "timeout=0\ndefault=0\n\n[anyOS]\nkernel=0\nparams=nogui\n")
  add_custom_command(
    OUTPUT "${DRIVER_TEST_SYSTEM}"
    # The image has no room for a second kernel next to the previous one.
    COMMAND ${CMAKE_COMMAND} -E rm -f ${_test}/driver-test.img
    COMMAND ${MKIMAGE_EXECUTABLE}
      --stage1 ${CMAKE_BINARY_DIR}/stage1.bin
      --stage2 ${CMAKE_BINARY_DIR}/stage2.bin
      --kernel ${KERNEL_ELF}
      --output ${_test}/driver-test.img
      --image-size 24
      --sysroot ${_test}/root
      --fs-start 128
      --boot-cfg ${_test}/boot.cfg
      --boot-logo ${BOOT_LOGO}
      --boot-font ${BOOT_FONT_BIN}
    COMMAND gzip -9nc ${_test}/driver-test.img > "${DRIVER_TEST_SYSTEM}.part"
    COMMAND ${CMAKE_COMMAND} -E rename "${DRIVER_TEST_SYSTEM}.part" "${DRIVER_TEST_SYSTEM}"
    DEPENDS ${CMAKE_BINARY_DIR}/stage1.bin ${CMAKE_BINARY_DIR}/stage2.bin ${KERNEL_ELF}
      ${MKIMAGE_EXECUTABLE} ${BOOT_LOGO} ${BOOT_FONT_BIN}
    COMMENT "Creating the test system for drivers"
    VERBATIM
  )
  # Names of the kernel's functions, for the debugger
  find_program(OBJCOPY_EXECUTABLE NAMES objcopy llvm-objcopy x86_64-elf-objcopy)
  if(OBJCOPY_EXECUTABLE)
    set(_symbols "${SYSROOT_DIR}/System/share/avm/kernel.sym.gz")
    add_custom_command(
      OUTPUT "${_symbols}"
      COMMAND ${OBJCOPY_EXECUTABLE} --only-keep-debug ${KERNEL_ELF} ${_test}/kernel.sym
      COMMAND gzip -9nc ${_test}/kernel.sym > "${_symbols}.part"
      COMMAND ${CMAKE_COMMAND} -E rename "${_symbols}.part" "${_symbols}"
      DEPENDS ${KERNEL_ELF}
      COMMENT "Collecting the kernel's symbols"
      VERBATIM
    )
    list(APPEND DRIVER_TEST_SYSTEM "${_symbols}")
  endif()
  # What drivers for this kernel can use. The first line names the kernel.
  set(_header "${SYSROOT_DIR}/System/share/avm/anyos_module.h")
  set(_interface "${CMAKE_SOURCE_DIR}/drivers/module/include/anyos_module.h")
  if(KERNEL_SOURCE_STAMP)
    add_custom_command(
      OUTPUT "${_header}"
      COMMAND sh -c "{ printf '/* anyOS %s */\\n' \"$(cat \"$1\")\" && cat \"$2\"; } > \"$3.part\"" sh
        ${KERNEL_SOURCE_STAMP} ${_interface} ${_header}
      COMMAND ${CMAKE_COMMAND} -E rename "${_header}.part" "${_header}"
      DEPENDS ${KERNEL_ELF} ${_interface}
      COMMENT "Adding the interface for drivers"
      VERBATIM
    )
    list(APPEND DRIVER_TEST_SYSTEM "${_header}")
  endif()
  # The commit whose libraries belong to this system, for building apps in it.
  if(ANYOS_WITH_SOURCE)
    set(_libraries "${SYSROOT_DIR}/System/share/anyos/libraries.commit")
    file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/share/anyos")
    add_custom_target(library-source
      COMMAND ${ANYOS_WITH_SOURCE} --libraries --stamp ${_libraries}
      BYPRODUCTS ${_libraries}
      COMMENT "Checking the commit of the libraries for apps"
    )
    list(APPEND DRIVER_TEST_SYSTEM "${_libraries}")
  endif()
  add_custom_target(driver_test_system DEPENDS ${DRIVER_TEST_SYSTEM})
  add_dependencies(programs driver_test_system)
  list(APPEND PROVISION_DEPS ${DRIVER_TEST_SYSTEM})
endif()

# Image layout:
#
#   * Single-partition (default exFAT system image)  — built by the fast C mkimage
#     tool.  Kernel + all sysroot files end up on one exFAT
#     filesystem starting at sector 128.
#
#   * Dual-partition (opt-in)  — built by the C mkimage.  Partition 1
#     (exFAT /boot, default
#     32 MiB) contains Stage2's required files + /System/krnl64;
#     Partition 2 (exFAT) holds
#     everything else — /System/bin, /Applications, /Users, /Libraries.
#     The kernel mounts them
#     as / and /boot respectively (see kernel/src/boot/x86/storage.rs).
if(ANYOS_DUAL_PARTITION)
  # Dual-partition path uses the same C mkimage, with --dual-partition
  # + --boot-partition-size-mib switching it to the two-partition
  # layout (see buildsystem/mkimage/src/mkimage.c:create_bios_image_dual).

  set(IMAGE_BUILD_CMD
    ${MKIMAGE_EXECUTABLE}
      --stage1 ${CMAKE_BINARY_DIR}/stage1.bin
      --stage2 ${CMAKE_BINARY_DIR}/stage2.bin
      --kernel ${KERNEL_ELF}
      --output ${DISK_IMAGE}
      --image-size ${ANYOS_IMAGE_SIZE_MIB}
      --sysroot ${SYSROOT_DIR}
      --fs-start 128
      --boot-cfg ${BOOT_CFG}
      --boot-logo ${BOOT_LOGO}
      --boot-font ${BOOT_FONT_BIN}
      --dual-partition
      --boot-partition-size-mib ${ANYOS_BOOT_PARTITION_SIZE_MIB}
      ${MKIMAGE_RESET_FLAG})
  set(IMAGE_BUILD_DEP ${MKIMAGE_EXECUTABLE})
  set(IMAGE_COMMENT "Creating dual-partition disk image (${ANYOS_IMAGE_SIZE_MIB} MiB, /boot ${ANYOS_BOOT_PARTITION_SIZE_MIB} MiB + / exFAT)")
else()
  set(IMAGE_BUILD_CMD
    ${MKIMAGE_EXECUTABLE}
      --stage1 ${CMAKE_BINARY_DIR}/stage1.bin
      --stage2 ${CMAKE_BINARY_DIR}/stage2.bin
      --kernel ${KERNEL_ELF}
      --output ${DISK_IMAGE}
      --image-size ${ANYOS_IMAGE_SIZE_MIB}
      --sysroot ${SYSROOT_DIR}
      --fs-start 128
      --boot-cfg ${BOOT_CFG}
      --boot-logo ${BOOT_LOGO}
      --boot-font ${BOOT_FONT_BIN}
      ${MKIMAGE_RESET_FLAG})
  set(IMAGE_BUILD_DEP ${MKIMAGE_EXECUTABLE})
  set(IMAGE_COMMENT "Creating bootable disk image (${ANYOS_IMAGE_SIZE_MIB} MiB, exFAT filesystem)")
endif()

add_custom_command(
  OUTPUT ${DISK_IMAGE}
  COMMAND ${IMAGE_BUILD_CMD}
  DEPENDS
    ${CMAKE_BINARY_DIR}/stage1.bin
    ${CMAKE_BINARY_DIR}/stage2.bin
    ${KERNEL_ELF}
    ${RUST_USER_BINS}
    ${SYSTEM_BINS}
    ${APP_BINS}
    ${DLL_BINS}
    ${DRIVER_BINS}
    ${NETWORK_FIRMWARE}
    ${SYSROOT_DIR}/.stamp
    ${SELFHOST_SYSROOT_DEPS}
    ${C_TOOLCHAIN_DEPS}
    ${CXX_TOOLCHAIN_DEPS}
    ${SYSROOT_DIR}/Libraries/system/buildsystem/.stamp
    ${IMAGE_BUILD_DEP}
    ${PROVISION_DEPS}
    ${BOOT_FONT_BIN}
    ${BOOT_CFG}
    ${BOOT_LOGO}
  COMMENT "${IMAGE_COMMENT}"
)

# ============================================================
# QEMU CPU model — expose SSE3/SSSE3/SSE4.1/SSE4.2/POPCNT
# ============================================================
set(QEMU_CPU_FLAGS -cpu qemu64,+sse3,+ssse3,+sse4.1,+sse4.2,+popcnt)

# ============================================================
# Targets
# ============================================================
add_custom_target(bootloader DEPENDS
  ${CMAKE_BINARY_DIR}/stage1.bin
  ${CMAKE_BINARY_DIR}/stage2.bin
)

add_custom_target(kernel DEPENDS ${KERNEL_ELF})

# ============================================================
# System Manifest (for delta updates)
# ============================================================
set(SYSTEM_MANIFEST "${CMAKE_BINARY_DIR}/system-manifest.json")
add_custom_command(
  OUTPUT ${SYSTEM_MANIFEST}
  COMMAND ${MKMANIFEST_EXECUTABLE}
    --sysroot ${SYSROOT_DIR}
    --version ${ANYOS_VERSION}
    -o ${SYSTEM_MANIFEST}
  DEPENDS
    ${MKMANIFEST_EXECUTABLE}
    programs
  COMMENT "Generating system-manifest.json for update system"
)

add_custom_target(manifest DEPENDS ${SYSTEM_MANIFEST})

add_custom_target(bios-image DEPENDS ${DISK_IMAGE} programs)

add_custom_target(run-bios
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive format=raw,file=${DISK_IMAGE}
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga std
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
  DEPENDS ${DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with legacy BIOS"
)

add_custom_target(run-vmware
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive format=raw,file=${DISK_IMAGE}
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga vmware
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
  DEPENDS ${DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with VMware SVGA II"
)

add_custom_target(run-vmware-debug
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive format=raw,file=${DISK_IMAGE}
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga vmware
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
    -s
  DEPENDS ${DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with VMware SVGA II + GDB server on :1234"
)

add_custom_target(run-ahci
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive id=hd0,if=none,format=raw,file=${DISK_IMAGE}
    -device ich9-ahci,id=ahci -device ide-hd,drive=hd0,bus=ahci.0
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga std
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
  DEPENDS ${DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with AHCI (SATA DMA)"
)

add_custom_target(run-ahci-vmware
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive id=hd0,if=none,format=raw,file=${DISK_IMAGE}
    -device ich9-ahci,id=ahci -device ide-hd,drive=hd0,bus=ahci.0
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga vmware
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
  DEPENDS ${DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with AHCI + VMware SVGA II"
)

add_custom_target(run-audio
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive format=raw,file=${DISK_IMAGE}
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga std
    -netdev user,id=net0 -device e1000,netdev=net0
    -device AC97,audiodev=audio0 -audiodev coreaudio,id=audio0
    -no-reboot -no-shutdown
  DEPENDS ${DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with AC'97 audio"
)

add_custom_target(run-usb
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive format=raw,file=${DISK_IMAGE}
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga vmware
    -netdev user,id=net0 -device e1000,netdev=net0
    -usb -device usb-kbd -device usb-mouse
    -no-reboot -no-shutdown
  DEPENDS ${DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with UHCI USB keyboard + mouse"
)

add_custom_target(run-usb-ehci
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive format=raw,file=${DISK_IMAGE}
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga vmware
    -netdev user,id=net0 -device e1000,netdev=net0
    -device ich9-usb-ehci1,id=ehci
    -device ich9-usb-uhci1,masterbus=ehci.0,firstport=0,multifunction=on
    -device usb-kbd,bus=ehci.0,port=1
    -device usb-mouse,bus=ehci.0,port=2
    -no-reboot -no-shutdown
  DEPENDS ${DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with EHCI USB keyboard + mouse"
)

add_custom_target(debug
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive format=raw,file=${DISK_IMAGE}
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga std
    -netdev user,id=net0 -device e1000,netdev=net0
    -s -S
    -no-reboot -no-shutdown
  DEPENDS ${DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU (debug mode, GDB on :1234)"
)

# ============================================================
# UEFI Boot Support
# ============================================================
set(UEFI_BOOTLOADER_EFI "${CMAKE_BINARY_DIR}/bootx64.efi")
set(UEFI_DISK_IMAGE "${CMAKE_BINARY_DIR}/anyos-uefi.img")
set(ANYOS_OVMF_CODE "" CACHE FILEPATH "Path to OVMF_CODE/edk2 x86_64 firmware for UEFI QEMU runs")
find_program(RUSTUP_EXECUTABLE rustup
  HINTS "$ENV{USERPROFILE}/.cargo/bin" "$ENV{HOME}/.cargo/bin")
set(UEFI_CARGO_COMMAND ${CARGO_EXECUTABLE})
if(RUSTUP_EXECUTABLE)
  # rust-toolchain.toml holds the only version number.
  set(UEFI_TOOLCHAIN "$ENV{RUSTUP_TOOLCHAIN}")
  if(NOT UEFI_TOOLCHAIN)
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/rust-toolchain.toml")
    file(STRINGS "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" UEFI_TOOLCHAIN REGEX "^channel")
    string(REGEX REPLACE "^channel = \"(.*)\"$" "\\1" UEFI_TOOLCHAIN "${UEFI_TOOLCHAIN}")
  endif()
  set(UEFI_CARGO_COMMAND ${RUSTUP_EXECUTABLE} run ${UEFI_TOOLCHAIN} cargo)
endif()
if(NOT ANYOS_OVMF_CODE)
  find_file(ANYOS_OVMF_CODE
    NAMES edk2-x86_64-code.fd OVMF_CODE.fd OVMF.fd
    PATHS
      /opt/homebrew/share/qemu
      /usr/share/OVMF
      /usr/share/edk2/x64
      /usr/share/qemu
      /usr/share/edk2-ovmf
    NO_DEFAULT_PATH)
endif()
if(ANYOS_OVMF_CODE)
  set(OVMF_FW "${ANYOS_OVMF_CODE}")
else()
  set(OVMF_FW "OVMF_CODE.fd")
  message(STATUS "OVMF firmware not found at configure time; run-uefi needs ANYOS_OVMF_CODE")
endif()

# Build UEFI bootloader. Its start menu offers only drivers that are in the image.
set(UEFI_DRIVER_MODULES "")
foreach(_module IN LISTS ANYOS_DRIVER_MODULES)
  get_filename_component(_module "${_module}" NAME)
  string(APPEND UEFI_DRIVER_MODULES "${_module}\\;")
endforeach()
# From AmdGraphics.cmake, which brings its driver without that list.
if(_amdgpu_stamp)
  string(APPEND UEFI_DRIVER_MODULES "amdgpu.mod\\;")
endif()
add_custom_command(
  OUTPUT ${UEFI_BOOTLOADER_EFI}
  COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings" "ANYOS_DRIVER_MODULES=${UEFI_DRIVER_MODULES}"
    "ANYOS_START_ENTRY=" # only for tests/lab/direct.py, never for an image from here
    ${UEFI_CARGO_COMMAND} build --release --quiet
    --manifest-path ${CMAKE_SOURCE_DIR}/bootloader/uefi/Cargo.toml
    --target-dir ${CMAKE_BINARY_DIR}/uefi-boot
    --target x86_64-unknown-uefi
    -Zbuild-std=core,alloc
    -Zbuild-std-features=compiler-builtins-mem
  COMMAND ${CMAKE_COMMAND} -E copy
    ${CMAKE_BINARY_DIR}/uefi-boot/x86_64-unknown-uefi/release/anyos-uefi-boot.efi
    ${UEFI_BOOTLOADER_EFI}
  DEPENDS
    ${CMAKE_SOURCE_DIR}/bootloader/uefi/Cargo.toml
    ${CMAKE_SOURCE_DIR}/bootloader/uefi/src/language.rs
    ${CMAKE_SOURCE_DIR}/bootloader/uefi/src/screen.rs
    ${CMAKE_SOURCE_DIR}/bootloader/uefi/src/tables.rs
    ${CMAKE_SOURCE_DIR}/kernel/src/graphics/boot_font.bin
    ${CMAKE_SOURCE_DIR}/bootloader/uefi/src/main.rs
    ${CMAKE_SOURCE_DIR}/bootloader/uefi/src/mode.rs
    ${CMAKE_SOURCE_DIR}/bootloader/uefi/src/pci.rs
    ${CMAKE_SOURCE_DIR}/bootloader/uefi/src/pmt.rs
    ${CMAKE_SOURCE_DIR}/kernel/src/boot_info/pmt.rs
    ${CMAKE_SOURCE_DIR}/kernel/src/boot_info/pci.rs
    ${CMAKE_SOURCE_DIR}/kernel/src/boot_info/lpss.rs
    ${CMAKE_SOURCE_DIR}/kernel/src/boot_info/smbios.rs
  COMMENT "Building UEFI bootloader"
)

# Create UEFI disk image (GPT + ESP + exFAT data partition)
add_custom_command(
  OUTPUT ${UEFI_DISK_IMAGE}
  COMMAND ${MKIMAGE_EXECUTABLE} --uefi
    --bootloader ${UEFI_BOOTLOADER_EFI}
    --kernel ${KERNEL_ELF}
    --output ${UEFI_DISK_IMAGE}
    --image-size ${ANYOS_IMAGE_SIZE_MIB}
    --sysroot ${SYSROOT_DIR}
    ${MKIMAGE_RESET_FLAG}
  DEPENDS
    ${UEFI_BOOTLOADER_EFI}
    ${KERNEL_ELF}
    ${RUST_USER_BINS}
    ${SYSTEM_BINS}
    ${APP_BINS}
    ${DLL_BINS}
    ${DRIVER_BINS}
    ${NETWORK_FIRMWARE}
    ${SYSROOT_DIR}/.stamp
    ${SELFHOST_SYSROOT_DEPS}
    ${C_TOOLCHAIN_DEPS}
    ${CXX_TOOLCHAIN_DEPS}
    ${SYSROOT_DIR}/Libraries/system/buildsystem/.stamp
    ${PROVISION_DEPS}
    ${MKIMAGE_EXECUTABLE}
  COMMENT "Creating UEFI bootable disk image (${ANYOS_IMAGE_SIZE_MIB} MiB, GPT + ESP + exFAT)"
)

add_custom_target(uefi-bootloader DEPENDS ${UEFI_BOOTLOADER_EFI})
add_custom_target(uefi-image DEPENDS ${UEFI_DISK_IMAGE} programs)

# Local diagnostic build. Firmware stays out of the regular sysroot and
# release images. Publish only after both mkimage passes succeed.
set(ANYOS_GPU_FIRMWARE_DIR "/lib/firmware" CACHE PATH "Local firmware tree for uefi-gpu-image")
set(ANYOS_GPU_VENDOR "both" CACHE STRING "Firmware selection for uefi-gpu-image")
set_property(CACHE ANYOS_GPU_VENDOR PROPERTY STRINGS amd nvidia both)
set(GPU_BOOT_DIR "${CMAKE_BINARY_DIR}/gpu-init")
set(GPU_BOOT_IMAGE "${GPU_BOOT_DIR}/anyos-gpu-test.img")
set(GPU_BOOT_OVERLAY "${GPU_BOOT_DIR}/firmware-${ANYOS_GPU_VENDOR}")
add_custom_target(uefi-gpu-image
  COMMAND ${PYTHON_EXECUTABLE} ${CMAKE_SOURCE_DIR}/scripts/stage-gpu-firmware.py
    --vendor ${ANYOS_GPU_VENDOR} --source ${ANYOS_GPU_FIRMWARE_DIR} --sysroot ${GPU_BOOT_OVERLAY}
  COMMAND ${MKIMAGE_EXECUTABLE} --uefi --reset
    --bootloader ${UEFI_BOOTLOADER_EFI} --kernel ${KERNEL_ELF}
    --output ${GPU_BOOT_IMAGE}.partial --image-size ${ANYOS_IMAGE_SIZE_MIB}
    --sysroot ${SYSROOT_DIR}
  COMMAND ${MKIMAGE_EXECUTABLE} --uefi
    --bootloader ${UEFI_BOOTLOADER_EFI} --kernel ${KERNEL_ELF}
    --output ${GPU_BOOT_IMAGE}.partial --image-size ${ANYOS_IMAGE_SIZE_MIB}
    --sysroot ${GPU_BOOT_OVERLAY}
  COMMAND ${CMAKE_COMMAND} -E rename ${GPU_BOOT_IMAGE}.partial ${GPU_BOOT_IMAGE}
  DEPENDS ${UEFI_BOOTLOADER_EFI} ${KERNEL_ELF} ${MKIMAGE_EXECUTABLE}
    programs ${PROVISION_DEPS}
  BYPRODUCTS ${GPU_BOOT_IMAGE}
  COMMENT "Creating a private UEFI image with verified GPU firmware"
  VERBATIM
)

# ── Fast KUnit image: kernel + UEFI bootloader only, NO userspace ────────────
# The in-kernel KUnit self-tests run during early boot (before the root FS is
# mounted / userspace starts) and then exit QEMU via isa-debug-exit, so a tiny
# image with an empty data partition is sufficient. Crucially this target does
# NOT depend on `programs`, so the test loop is just: rebuild kernel -> small
# image -> boot, instead of rebuilding + packing the whole 4 GiB userspace.
# Build with -DANYOS_KUNIT=ON so the kernel carries the `kunit` feature.
set(KUNIT_DISK_IMAGE "${CMAKE_BINARY_DIR}/anyos-kunit.img")
add_custom_command(
  OUTPUT ${KUNIT_DISK_IMAGE}
  COMMAND ${MKIMAGE_EXECUTABLE} --uefi
    --bootloader ${UEFI_BOOTLOADER_EFI}
    --kernel ${KERNEL_ELF}
    --output ${KUNIT_DISK_IMAGE}
    --image-size 128
    --reset
  DEPENDS
    ${UEFI_BOOTLOADER_EFI}
    ${KERNEL_ELF}
    ${MKIMAGE_EXECUTABLE}
  COMMENT "Creating minimal KUnit image (kernel + UEFI bootloader, no userspace)"
)
add_custom_target(kunit-image DEPENDS ${KUNIT_DISK_IMAGE})

add_custom_target(run-uefi
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive if=pflash,format=raw,readonly=on,file=${OVMF_FW}
    -device ich9-ahci,id=ahci0
    -drive id=disk0,file=${UEFI_DISK_IMAGE},format=raw,if=none
    -device ide-hd,drive=disk0,bus=ahci0.0
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga vmware
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
  DEPENDS ${UEFI_DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with UEFI (OVMF + AHCI + VMware SVGA)"
)

add_custom_target(run-uefi-std
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive if=pflash,format=raw,readonly=on,file=${OVMF_FW}
    -device ich9-ahci,id=ahci0
    -drive id=disk0,file=${UEFI_DISK_IMAGE},format=raw,if=none
    -device ide-hd,drive=disk0,bus=ahci0.0
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga std
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
  DEPENDS ${UEFI_DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU with UEFI (OVMF + AHCI + Bochs VGA)"
)

if(ANYOS_BOOT_MODE STREQUAL "uefi")
  add_custom_target(image ALL DEPENDS uefi-image)
  add_custom_target(run DEPENDS run-uefi)
else()
  add_custom_target(image ALL DEPENDS bios-image)
  add_custom_target(run DEPENDS run-bios)
endif()

# ============================================================
# ISO 9660 Live CD Support (El Torito BIOS and UEFI boot)
# ============================================================
set(ISO_IMAGE "${CMAKE_BINARY_DIR}/anyos.iso")
option(ANYOS_ISO_LXE_BASE "Include the offline Debian base in installer media" ON)
if(ANYOS_ISO_LXE_BASE)
  set(ISO_LXE "${CMAKE_BINARY_DIR}/iso-lxe.tar")
  set(ISO_LXE_ARGS --iso-lxe "${ISO_LXE}")
  set(LXE_CACHE "${CMAKE_BINARY_DIR}/common-base/packages" CACHE PATH "Verified LXE package cache")
  add_custom_command(
    OUTPUT "${ISO_LXE}"
    COMMAND python3 ${CMAKE_SOURCE_DIR}/scripts/lxe-base.py fetch --cache "${LXE_CACHE}"
    COMMAND python3 ${CMAKE_SOURCE_DIR}/scripts/lxe-base.py installer --cache "${LXE_CACHE}" --output "${ISO_LXE}"
    DEPENDS scripts/lxe-base.py scripts/lxe-bookworm-amd64.lock.json libs/liblxecore/src/config.rs
    VERBATIM)
endif()

add_custom_command(
  OUTPUT ${ISO_IMAGE}
  COMMAND ${CMAKE_COMMAND} -E rm -rf "${CMAKE_BINARY_DIR}/iso-accounts/System/users"
  COMMAND ${CMAKE_COMMAND} -E make_directory "${CMAKE_BINARY_DIR}/iso-accounts/System/users/perm"
  COMMAND ${CMAKE_COMMAND}
    -DUSERS_CONF=${CMAKE_SOURCE_DIR}/config/release-users.conf
    -DCONFIG_DIR=${CMAKE_SOURCE_DIR}/config
    -DSYSROOT_DIR=${CMAKE_BINARY_DIR}/iso-accounts
    -P ${CMAKE_SOURCE_DIR}/config/provision_users.cmake
  COMMAND ${CMAKE_COMMAND} -E rm -rf "${CMAKE_BINARY_DIR}/live-accounts"
  COMMAND ${CMAKE_COMMAND} -E make_directory "${CMAKE_BINARY_DIR}/live-accounts/System/users/perm"
  COMMAND ${CMAKE_COMMAND}
    -DUSERS_CONF=${CMAKE_SOURCE_DIR}/config/live-users.conf
    -DCONFIG_DIR=${CMAKE_SOURCE_DIR}/config
    -DSYSROOT_DIR=${CMAKE_BINARY_DIR}/live-accounts
    -P ${CMAKE_SOURCE_DIR}/config/provision_users.cmake
  COMMAND python3 ${CMAKE_SOURCE_DIR}/scripts/installer_iso.py
    ${MKIMAGE_EXECUTABLE} ${ANYOS_VERSION} ${INSTALLER_BUNDLE} --iso ${ISO_LXE_ARGS}
    --iso-users ${CMAKE_BINARY_DIR}/iso-accounts/System/users
    --live-accounts ${CMAKE_BINARY_DIR}/live-accounts
    --boot-cfg ${CMAKE_SOURCE_DIR}/config/live-boot.cfg
    --boot-font ${BOOT_FONT_BIN}
    --bootloader ${UEFI_BOOTLOADER_EFI}
    --stage1 ${CMAKE_BINARY_DIR}/stage1.bin
    --stage2 ${CMAKE_BINARY_DIR}/stage2.bin
    --kernel ${KERNEL_ELF}
    --output ${ISO_IMAGE}
    --sysroot ${SYSROOT_DIR}
  DEPENDS
    ${UEFI_BOOTLOADER_EFI}
    ${CMAKE_BINARY_DIR}/stage1.bin
    ${CMAKE_BINARY_DIR}/stage2.bin
    ${KERNEL_ELF}
    ${RUST_USER_BINS}
    ${SYSTEM_BINS}
    ${DLL_BINS}
    ${NETWORK_FIRMWARE}
    ${NETWORK_CONFIG_SYSROOT}
    ${SYSROOT_DIR}/.stamp
    ${ISO_LXE}
    ${ISO_SYSROOT_DEPS}
    ${APP_BINS}
    ${DRIVER_TEST_SYSTEM}
    ${SYSROOT_DIR}/boot/stage1.bin
    ${SYSROOT_DIR}/boot/stage2.bin
    ${CMAKE_SOURCE_DIR}/scripts/installer_iso.py
    ${CMAKE_SOURCE_DIR}/scripts/pack_update.py
    ${CMAKE_SOURCE_DIR}/config/release-users.conf
    ${CMAKE_SOURCE_DIR}/config/live-users.conf
    ${CMAKE_SOURCE_DIR}/config/live-boot.cfg
    ${BOOT_FONT_BIN}
    ${CMAKE_SOURCE_DIR}/config/provision_users.cmake
    ${C_TOOLCHAIN_DEPS}
    ${CXX_TOOLCHAIN_DEPS}
    ${SYSROOT_DIR}/Libraries/system/buildsystem/.stamp
    ${MKIMAGE_EXECUTABLE}
  COMMENT "Creating bootable ISO 9660 image (El Torito, BIOS and UEFI boot)"
)

add_custom_target(iso DEPENDS ${ISO_IMAGE} programs)

add_custom_target(run-cdrom
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -cdrom ${ISO_IMAGE}
    -boot d
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga vmware
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
  DEPENDS ${ISO_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS from ISO (CD-ROM boot with VMware SVGA)"
)

add_custom_target(run-cdrom-std
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -cdrom ${ISO_IMAGE}
    -boot d
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga std
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
  DEPENDS ${ISO_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS from ISO (CD-ROM boot with Bochs VGA)"
)

add_custom_target(run-cdrom-with-disk
  COMMAND ${QEMU_EXECUTABLE}
    ${QEMU_CPU_FLAGS}
    -drive format=raw,file=${DISK_IMAGE}
    -cdrom ${ISO_IMAGE}
    -m 1024M
    -smp cpus=4
    -serial stdio
    -vga vmware
    -netdev user,id=net0 -device e1000,netdev=net0
    -no-reboot -no-shutdown
  DEPENDS ${DISK_IMAGE} ${ISO_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS with HDD + CD-ROM (VMware SVGA)"
)

# ============================================================
# ARM64 Disk Image + QEMU Targets
# ============================================================
set(KERNEL_ARM64_ELF "${CMAKE_BINARY_DIR}/kernel/aarch64-anyos/release/anyos_kernel.elf")
set(ARM64_DISK_IMAGE "${CMAKE_BINARY_DIR}/anyos-arm64.img")

# Create ARM64 disk image (GPT + exFAT data partition, no bootloader)
add_custom_command(
  OUTPUT ${ARM64_DISK_IMAGE}
  COMMAND ${MKIMAGE_EXECUTABLE} --arm64
    --output ${ARM64_DISK_IMAGE}
    --image-size ${ANYOS_IMAGE_SIZE_MIB}
    --sysroot ${SYSROOT_DIR}
    ${MKIMAGE_RESET_FLAG}
  DEPENDS
    ${RUST_USER_BINS}
    ${SYSTEM_BINS}
    ${APP_BINS}
    ${DLL_BINS}
    ${NETWORK_CONFIG_SYSROOT}
    ${SYSROOT_DIR}/.stamp
    ${SELFHOST_SYSROOT_DEPS}
    ${MKIMAGE_EXECUTABLE}
  COMMENT "Creating ARM64 disk image (${ANYOS_IMAGE_SIZE_MIB} MiB, GPT + exFAT)"
)

add_custom_target(arm64-image DEPENDS ${ARM64_DISK_IMAGE} programs)

add_custom_target(run-arm64
  COMMAND qemu-system-aarch64
    -M virt,gic-version=3 -cpu cortex-a72
    -m 512M -nographic
    -kernel ${KERNEL_ARM64_ELF}
    -drive if=none,format=raw,file=${ARM64_DISK_IMAGE},id=hd0
    -device virtio-blk-device,drive=hd0
    -device virtio-gpu-device
    -device virtio-keyboard-device
    -device virtio-mouse-device
    -serial stdio
    -no-reboot -no-shutdown
  DEPENDS kernel-arm64 ${ARM64_DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU (AArch64, virt machine + disk)"
)

add_custom_target(run-arm64-debug
  COMMAND qemu-system-aarch64
    -M virt,gic-version=3 -cpu cortex-a72
    -m 512M -nographic
    -kernel ${KERNEL_ARM64_ELF}
    -drive if=none,format=raw,file=${ARM64_DISK_IMAGE},id=hd0
    -device virtio-blk-device,drive=hd0
    -device virtio-gpu-device
    -device virtio-keyboard-device
    -device virtio-mouse-device
    -serial stdio
    -s -S
    -no-reboot -no-shutdown
  DEPENDS kernel-arm64 ${ARM64_DISK_IMAGE}
  USES_TERMINAL
  COMMENT "Launching anyOS in QEMU (AArch64, debug mode, GDB on :1234)"
)
