# ============================================================
# 1. Bootloader Stage 1 (MBR)
# ============================================================
add_custom_command(
  OUTPUT ${CMAKE_BINARY_DIR}/stage1.bin
  COMMAND ${NASM_EXECUTABLE} -w-all -f bin
    -o ${CMAKE_BINARY_DIR}/stage1.bin
    ${CMAKE_SOURCE_DIR}/bootloader/stage1/boot.asm
  DEPENDS ${CMAKE_SOURCE_DIR}/bootloader/stage1/boot.asm
  COMMENT "Assembling Stage 1 bootloader (MBR)"
)

# ============================================================
# 2. Bootloader Stage 2
# ============================================================
set(STAGE2_SOURCES
  ${CMAKE_SOURCE_DIR}/bootloader/stage2/stage2.asm
)

add_custom_command(
  OUTPUT ${CMAKE_BINARY_DIR}/stage2.bin
  COMMAND ${NASM_EXECUTABLE} -w-all -f bin
    -I ${CMAKE_SOURCE_DIR}/bootloader/stage2/
    -o ${CMAKE_BINARY_DIR}/stage2.bin
    ${CMAKE_SOURCE_DIR}/bootloader/stage2/stage2.asm
  DEPENDS
    ${CMAKE_SOURCE_DIR}/bootloader/stage2/stage2.asm
    ${CMAKE_SOURCE_DIR}/bootloader/stage2/a20.asm
    ${CMAKE_SOURCE_DIR}/bootloader/stage2/memory_map.asm
    ${CMAKE_SOURCE_DIR}/bootloader/stage2/disk.asm
    ${CMAKE_SOURCE_DIR}/bootloader/stage2/protected_mode.asm
  COMMENT "Assembling Stage 2 bootloader"
)

# ============================================================
# 3. Kernel ASM stubs
# ============================================================
set(KERNEL_ASM_SOURCES
  ${CMAKE_SOURCE_DIR}/kernel/asm/x86/boot.asm
  ${CMAKE_SOURCE_DIR}/kernel/asm/x86/interrupts.asm
  ${CMAKE_SOURCE_DIR}/kernel/asm/x86/context_switch.asm
  ${CMAKE_SOURCE_DIR}/kernel/asm/x86/syscall_fast.asm
)

set(KERNEL_ASM_OBJECTS "")
foreach(ASM_SRC ${KERNEL_ASM_SOURCES})
  get_filename_component(ASM_NAME ${ASM_SRC} NAME_WE)
  set(ASM_OBJ ${CMAKE_BINARY_DIR}/kernel_asm_${ASM_NAME}.o)
  add_custom_command(
    OUTPUT ${ASM_OBJ}
    COMMAND ${NASM_EXECUTABLE} -w-all -f elf64
      -o ${ASM_OBJ}
      ${ASM_SRC}
    DEPENDS ${ASM_SRC}
    COMMENT "Assembling kernel/asm/x86/${ASM_NAME}.asm"
  )
  list(APPEND KERNEL_ASM_OBJECTS ${ASM_OBJ})
endforeach()

# Build comma-separated list for passing to Cargo (avoid CMake ';' and CMD '|' pipe)
string(REPLACE ";" "," KERNEL_ASM_OBJECTS_STR "${KERNEL_ASM_OBJECTS}")

# AP trampoline — assembled as flat binary (not ELF), included via include_bytes!
set(AP_TRAMPOLINE_BIN ${CMAKE_BINARY_DIR}/ap_trampoline.bin)
add_custom_command(
  OUTPUT ${AP_TRAMPOLINE_BIN}
  COMMAND ${NASM_EXECUTABLE} -w-all -f bin
    -o ${AP_TRAMPOLINE_BIN}
    ${CMAKE_SOURCE_DIR}/kernel/asm/x86/ap_trampoline.asm
  DEPENDS ${CMAKE_SOURCE_DIR}/kernel/asm/x86/ap_trampoline.asm
  COMMENT "Assembling AP trampoline (flat binary)"
)

# ============================================================
# 4. Kernel (Cargo build)
# ============================================================
set(CARGO_FEATURES_LIST "")
if(ANYOS_DEBUG_VERBOSE)
  list(APPEND CARGO_FEATURES_LIST "debug_verbose")
endif()
if(ANYOS_ARCH STREQUAL "arm64")
  list(APPEND CARGO_FEATURES_LIST "debug_verbose")
endif()
if(ANYOS_KUNIT)
  list(APPEND CARGO_FEATURES_LIST "kunit")
endif()
# On in published versions. It only reads there, see docs/remote-driver-assistance.md
option(ANYOS_DRIVER_ASSISTANCE "Include Remote Driver Assistance" OFF)
if(ANYOS_DRIVER_ASSISTANCE)
  list(APPEND CARGO_FEATURES_LIST "driver-visit")
endif()
# Brings the key of the developer into the kernel. Not for published versions
# until the user has decided that.
option(ANYOS_VISIT_DRIVERS "Visits of Remote Driver Assistance may load signed drivers" OFF)
if(ANYOS_VISIT_DRIVERS)
  if(NOT ANYOS_DRIVER_ASSISTANCE)
    message(FATAL_ERROR "ANYOS_VISIT_DRIVERS needs ANYOS_DRIVER_ASSISTANCE")
  endif()
  list(APPEND CARGO_FEATURES_LIST "visit-drivers")
endif()
# Drivers of a visit may stay on the computer they were signed for. Stable
# versions may have this once it is finished.
option(ANYOS_KEPT_DRIVERS "Signed drivers of a visit may stay after it" OFF)
if(ANYOS_KEPT_DRIVERS)
  if(NOT ANYOS_DRIVER_ASSISTANCE)
    message(FATAL_ERROR "ANYOS_KEPT_DRIVERS needs ANYOS_DRIVER_ASSISTANCE")
  endif()
  list(APPEND CARGO_FEATURES_LIST "kept-drivers")
endif()
# Asks every PS/2 mouse at the start. Not tested on a real notebook yet, so it
# is only for Testing versions. Without it the start is as it was before.
option(ANYOS_PS2_SYNAPTICS "Read the fingers of Synaptics, ELAN and ALPS touchpads on PS/2" OFF)
if(ANYOS_PS2_SYNAPTICS)
  list(APPEND CARGO_FEATURES_LIST "ps2-synaptics")
endif()
# Takes Synaptics touchpads that can do so to the SMBus. If that fails, they stay
# on PS/2. An attempt that has only been checked with models.
option(ANYOS_SMBUS_TOUCHPAD "Read Synaptics touchpads over the SMBus" OFF)
if(ANYOS_SMBUS_TOUCHPAD)
  if(NOT ANYOS_PS2_SYNAPTICS)
    message(FATAL_ERROR "ANYOS_SMBUS_TOUCHPAD needs ANYOS_PS2_SYNAPTICS")
  endif()
  list(APPEND CARGO_FEATURES_LIST "smbus-touchpad")
endif()
set(CARGO_FEATURES_ARG "")
if(CARGO_FEATURES_LIST)
  string(JOIN "," CARGO_FEATURES_STR ${CARGO_FEATURES_LIST})
  set(CARGO_FEATURES_ARG "--features;${CARGO_FEATURES_STR}")
endif()

# Collect all kernel .rs source files so CMake re-invokes Cargo when any change.
# CONFIGURE_DEPENDS makes CMake re-glob at build time if files are added/removed.
file(GLOB_RECURSE KERNEL_RS_SOURCES CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/kernel/src/*.rs"
  "${CMAKE_SOURCE_DIR}/kernel/src/arch/x86/pad_aml/*.c"
  "${CMAKE_SOURCE_DIR}/kernel/src/arch/x86/pad_aml/*.h"
  "${CMAKE_SOURCE_DIR}/third_party/uacpi/source/*.c"
  "${CMAKE_SOURCE_DIR}/third_party/uacpi/include/*.h"
  "${CMAKE_SOURCE_DIR}/drivers/usb/*.rs"
  "${CMAKE_SOURCE_DIR}/drivers/network/*.rs"
  "${CMAKE_SOURCE_DIR}/drivers/network/iwl_wifi/board.h"
  "${CMAKE_SOURCE_DIR}/drivers/compat/*.c"
  "${CMAKE_SOURCE_DIR}/drivers/compat/*.h"
  "${CMAKE_SOURCE_DIR}/third_party/rtw88/*.c"
  "${CMAKE_SOURCE_DIR}/third_party/rtw88/*.h"
  "${CMAKE_SOURCE_DIR}/third_party/rtw89/*.c"
  "${CMAKE_SOURCE_DIR}/third_party/rtw89/*.h"
  "${CMAKE_SOURCE_DIR}/drivers/input/*.rs"
  "${CMAKE_SOURCE_DIR}/drivers/module/*.rs"
  "${CMAKE_SOURCE_DIR}/drivers/platform/*.rs"
  "${CMAKE_SOURCE_DIR}/drivers/nt/*.rs"
  "${CMAKE_SOURCE_DIR}/drivers/storage/*.rs"
  "${CMAKE_SOURCE_DIR}/drivers/gpu/amd/*.rs"
  "${CMAKE_SOURCE_DIR}/drivers/gpu/amd/*.gfx*"
  "${CMAKE_SOURCE_DIR}/drivers/gpu/nvidia/*.rs"
  "${CMAKE_SOURCE_DIR}/drivers/gpu/nvidia/*.sm*"
  "${CMAKE_SOURCE_DIR}/libs/libregstore/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libregstore/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/libs/libuserdirs/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libuserdirs/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/libs/libkeymap/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libkeymap/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/libs/libgpu_abi/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libgpu_abi/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/libs/libwifi/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libwifi/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/libs/libwxeui/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libiso/src/*.rs"
  # In-kernel SquashFS uses these bounded codecs and parser directly.
  "${CMAKE_SOURCE_DIR}/libs/libzip/src/crc32.rs"
  "${CMAKE_SOURCE_DIR}/libs/libzip/src/deflate.rs"
  "${CMAKE_SOURCE_DIR}/libs/libzip/src/inflate.rs"
  "${CMAKE_SOURCE_DIR}/libs/libzip/src/xz.rs"
  "${CMAKE_SOURCE_DIR}/libs/libzip/src/zlib.rs"
  "${CMAKE_SOURCE_DIR}/libs/libzip_client/src/squashfs.rs"
  "${CMAKE_SOURCE_DIR}/libs/libzip_client/src/squashfs/*.rs"
)

set(ANYOS_BUILD_STD_ARGS
  "-Zbuild-std=core,alloc"
  "-Zbuild-std-features=compiler-builtins-mem"
)

# The kernel names the commit it was built from.
set(ANYOS_WITH_SOURCE "")
if(PYTHON_EXECUTABLE)
  set(ANYOS_WITH_SOURCE "${PYTHON_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/with_source.py")
  # Looked at in every build; the kernel follows only when the commit changes.
  set(KERNEL_SOURCE_STAMP ${CMAKE_BINARY_DIR}/kernel-source.commit)
  add_custom_target(kernel-source
    COMMAND ${ANYOS_WITH_SOURCE} --stamp ${KERNEL_SOURCE_STAMP}
    BYPRODUCTS ${KERNEL_SOURCE_STAMP}
    COMMENT "Checking the commit of the kernel sources"
  )
endif()

find_package(Python3 REQUIRED COMPONENTS Interpreter)
# ── x86_64 kernel build ──────────────────────────────────────────────
# Otherwise the compiler splits the kernel into parts, and every change can
# move the borders: system calls nobody touched then take up to 7 % more or
# fewer instructions. One part takes twice as long to build.
option(ANYOS_KERNEL_ONE_UNIT "Compile the kernel in one piece, for releases" OFF)
set(KERNEL_UNITS "")
if(ANYOS_KERNEL_ONE_UNIT)
  set(KERNEL_UNITS "CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1")
endif()

add_custom_command(
  OUTPUT ${CMAKE_BINARY_DIR}/kernel/x86_64-anyos/release/anyos_kernel.elf
  COMMAND ${CMAKE_COMMAND} -E env
    ${KERNEL_UNITS}
    "ANYOS_ASM_OBJECTS=${KERNEL_ASM_OBJECTS_STR}"
    "ANYOS_AP_TRAMPOLINE=${AP_TRAMPOLINE_BIN}"
    "ANYOS_VERSION=${ANYOS_VERSION}"
    "RUSTFLAGS=-C force-frame-pointers=yes -Awarnings"
    ${ANYOS_WITH_SOURCE} ${CARGO_EXECUTABLE} build --release --quiet
    --manifest-path ${CMAKE_SOURCE_DIR}/kernel/Cargo.toml
    --target ${CMAKE_SOURCE_DIR}/x86_64-anyos.json
    --target-dir ${CMAKE_BINARY_DIR}/kernel
    ${ANYOS_BUILD_STD_ARGS}
    ${CARGO_FEATURES_ARG}
  COMMAND ${Python3_EXECUTABLE} ${CMAKE_SOURCE_DIR}/tests/assist/closed.py
    ${CMAKE_BINARY_DIR}/kernel/x86_64-anyos/release/anyos_kernel.elf $<$<BOOL:${ANYOS_VISIT_DRIVERS}>:--open> $<$<BOOL:${ANYOS_KEPT_DRIVERS}>:--kept>
  DEPENDS
    ${KERNEL_ASM_OBJECTS}
    ${AP_TRAMPOLINE_BIN}
    ${CMAKE_SOURCE_DIR}/kernel/Cargo.toml
    ${CMAKE_SOURCE_DIR}/kernel/build.rs
    ${CMAKE_SOURCE_DIR}/kernel/link.ld
    ${CMAKE_SOURCE_DIR}/x86_64-anyos.json
    ${KERNEL_RS_SOURCES}
    ${KERNEL_SOURCE_STAMP}
  DEPFILE ${CMAKE_BINARY_DIR}/kernel/x86_64-anyos/release/anyos_kernel.d
  WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
  COMMENT "Building kernel with Cargo (x86_64)"
)

# ============================================================
# 5. ARM64 Kernel Build
# ============================================================

# ARM64 ASM stubs (assembled with clang, not NASM)
set(KERNEL_ARM64_ASM_SOURCES
  ${CMAKE_SOURCE_DIR}/kernel/asm/aarch64/boot.S
  ${CMAKE_SOURCE_DIR}/kernel/asm/aarch64/exceptions.S
  ${CMAKE_SOURCE_DIR}/kernel/asm/aarch64/context_switch.S
  ${CMAKE_SOURCE_DIR}/kernel/asm/aarch64/ap_startup.S
)

set(KERNEL_ARM64_ASM_OBJECTS "")
foreach(ASM_SRC ${KERNEL_ARM64_ASM_SOURCES})
  get_filename_component(ASM_NAME ${ASM_SRC} NAME_WE)
  set(ASM_OBJ ${CMAKE_BINARY_DIR}/kernel_arm64_${ASM_NAME}.o)
  add_custom_command(
    OUTPUT ${ASM_OBJ}
    COMMAND clang --target=aarch64-none-elf -c -o ${ASM_OBJ} ${ASM_SRC}
    DEPENDS ${ASM_SRC}
    COMMENT "Assembling kernel/asm/aarch64/${ASM_NAME}.S (AArch64)"
  )
  list(APPEND KERNEL_ARM64_ASM_OBJECTS ${ASM_OBJ})
endforeach()

string(REPLACE ";" "," KERNEL_ARM64_ASM_OBJECTS_STR "${KERNEL_ARM64_ASM_OBJECTS}")

# ARM64 kernel Cargo build
add_custom_command(
  OUTPUT ${CMAKE_BINARY_DIR}/kernel/aarch64-anyos/release/anyos_kernel.elf
  COMMAND ${CMAKE_COMMAND} -E env
    "ANYOS_ASM_OBJECTS=${KERNEL_ARM64_ASM_OBJECTS_STR}"
    "ANYOS_VERSION=${ANYOS_VERSION}"
    "RUSTFLAGS=-Awarnings"
    ${ANYOS_WITH_SOURCE} ${CARGO_EXECUTABLE} build --release --quiet
    --manifest-path ${CMAKE_SOURCE_DIR}/kernel/Cargo.toml
    --target ${CMAKE_SOURCE_DIR}/aarch64-anyos.json
    --target-dir ${CMAKE_BINARY_DIR}/kernel
    ${ANYOS_BUILD_STD_ARGS}
    ${CARGO_FEATURES_ARG}
  DEPENDS
    ${KERNEL_ARM64_ASM_OBJECTS}
    ${CMAKE_SOURCE_DIR}/kernel/Cargo.toml
    ${CMAKE_SOURCE_DIR}/kernel/build.rs
    ${CMAKE_SOURCE_DIR}/kernel/link_arm64.ld
    ${CMAKE_SOURCE_DIR}/aarch64-anyos.json
    ${KERNEL_RS_SOURCES}
    ${KERNEL_SOURCE_STAMP}
  DEPFILE ${CMAKE_BINARY_DIR}/kernel/aarch64-anyos/release/anyos_kernel.d
  WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
  COMMENT "Building kernel with Cargo (AArch64)"
)

add_custom_target(kernel-arm64 DEPENDS
  ${CMAKE_BINARY_DIR}/kernel/aarch64-anyos/release/anyos_kernel.elf
)
