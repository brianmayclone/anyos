# ============================================================
# 5. User Programs (flat binaries)
# ============================================================
set(SYSROOT_DIR "${CMAKE_BINARY_DIR}/sysroot")
set(FILTERED_COPY_SCRIPT "${CMAKE_SOURCE_DIR}/cmake/CopyTreeFiltered.cmake")

# ── Architecture-dependent target selection ──
if(ANYOS_ARCH STREQUAL "arm64")
  set(USER_TARGET_JSON "${CMAKE_SOURCE_DIR}/aarch64-anyos-user.json")
  set(USER_TARGET_TRIPLE "aarch64-anyos-user")
  set(KERNEL_TARGET_JSON "${CMAKE_SOURCE_DIR}/aarch64-anyos.json")
  set(KERNEL_TARGET_TRIPLE "aarch64-anyos")
else()
  set(USER_TARGET_JSON "${CMAKE_SOURCE_DIR}/x86_64-anyos-user.json")
  set(USER_TARGET_TRIPLE "x86_64-anyos-user")
  set(KERNEL_TARGET_JSON "${CMAKE_SOURCE_DIR}/x86_64-anyos.json")
  set(KERNEL_TARGET_TRIPLE "x86_64-anyos")
endif()
set(ANYOS_BUILD_STD_ARGS
  "-Zbuild-std=core,alloc"
  "-Zbuild-std-features=compiler-builtins-mem"
)
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/bin")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/sbin")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/users")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/users/perm")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Users")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/tmp")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/system/tests")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/libc64/include")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/libc64/include/sys")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/libc64/include/netinet")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/libc64/include/arpa")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/libc64/include/net")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/libc64/lib")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/libcxx/include")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/libcxx/lib")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Applications")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Applications/Management")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/src")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/system/src")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/Drivers")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/Drivers/gpu")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/Drivers/storage")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/Drivers/network")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/Drivers/input")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/Drivers/audio")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/Drivers/bus")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/Drivers/system")
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/firmware/avm")

# Copy buildsystem tool sources to sysroot for self-hosting on anyOS
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/Libraries/system/buildsystem/.stamp
  COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/Libraries/system/buildsystem
  COMMAND ${CMAKE_COMMAND} -E copy_directory
    ${BUILDSYSTEM_DIR}/anyelf ${SYSROOT_DIR}/Libraries/system/buildsystem/anyelf
  COMMAND ${CMAKE_COMMAND} -E copy_directory
    ${BUILDSYSTEM_DIR}/mkimage ${SYSROOT_DIR}/Libraries/system/buildsystem/mkimage
  COMMAND ${CMAKE_COMMAND} -E copy_directory
    ${BUILDSYSTEM_DIR}/anyld ${SYSROOT_DIR}/Libraries/system/buildsystem/anyld
  COMMAND ${CMAKE_COMMAND} -E touch ${SYSROOT_DIR}/Libraries/system/buildsystem/.stamp
  DEPENDS ${ANYELF_SRCS} ${MKIMAGE_SRCS} ${ANYLD_SRCS}
  COMMENT "Installing buildsystem tool sources to sysroot"
)

set(ANYOS_SELFHOST_ROOT "${SYSROOT_DIR}/Libraries/system/src/anyos")
file(GLOB_RECURSE ANYOS_SELFHOST_ANYRC_SRCS CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/libs/anyrc/*"
  "${CMAKE_SOURCE_DIR}/libs/libwifi/*"
  "${CMAKE_SOURCE_DIR}/drivers/network/wifi/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libgpu_abi/*"
  "${CMAKE_SOURCE_DIR}/libs/libinfer/*"
  "${CMAKE_SOURCE_DIR}/libs/libai/*"
  "${CMAKE_SOURCE_DIR}/libs/libhttps/*"
  "${CMAKE_SOURCE_DIR}/libs/libmcp/*"
  "${CMAKE_SOURCE_DIR}/libs/stdlib/*"
  "${CMAKE_SOURCE_DIR}/libs/libstd/*"
  "${CMAKE_SOURCE_DIR}/libs/libheap/*"
  "${CMAKE_SOURCE_DIR}/libs/libuserdirs/*"
  "${CMAKE_SOURCE_DIR}/libs/libusermove/*"
  "${CMAKE_SOURCE_DIR}/libs/dynlink/*"
  "${CMAKE_SOURCE_DIR}/libs/libcorevm_client/*"
  "${CMAKE_SOURCE_DIR}/libs/libhttp_client/*"
  "${CMAKE_SOURCE_DIR}/libs/libzip_client/*"
  "${CMAKE_SOURCE_DIR}/bin/acargo/*"
  "${CMAKE_SOURCE_DIR}/bin/anyrc/*"
)

add_custom_command(
  OUTPUT ${ANYOS_SELFHOST_ROOT}/.stamp
  COMMAND ${CMAKE_COMMAND} -E make_directory ${ANYOS_SELFHOST_ROOT}
  COMMAND ${CMAKE_COMMAND} -E make_directory ${ANYOS_SELFHOST_ROOT}/bin
  COMMAND ${CMAKE_COMMAND} -E make_directory ${ANYOS_SELFHOST_ROOT}/libs
  COMMAND ${CMAKE_COMMAND} -E make_directory ${ANYOS_SELFHOST_ROOT}/docs
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    ${CMAKE_SOURCE_DIR}/Cargo.toml
    ${ANYOS_SELFHOST_ROOT}/Cargo.toml
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    ${CMAKE_SOURCE_DIR}/Cargo.lock
    ${ANYOS_SELFHOST_ROOT}/Cargo.lock
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    ${CMAKE_SOURCE_DIR}/VERSION
    ${ANYOS_SELFHOST_ROOT}/VERSION
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/anyrc
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/anyrc
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libwifi
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libwifi
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/drivers/network/wifi
    -DDST=${ANYOS_SELFHOST_ROOT}/drivers/network/wifi
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libgpu_abi
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libgpu_abi
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libinfer
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libinfer
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libai
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libai
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libhttps
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libhttps
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libmcp
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libmcp
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/stdlib
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/stdlib
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libstd
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libstd
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libheap
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libheap
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libuserdirs
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libuserdirs
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/dynlink
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/dynlink
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libcorevm_client
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libcorevm_client
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libhttp_client
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libhttp_client
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libzip_client
    -DDST=${ANYOS_SELFHOST_ROOT}/libs/libzip_client
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/bin/acargo
    -DDST=${ANYOS_SELFHOST_ROOT}/bin/acargo
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/bin/anyrc
    -DDST=${ANYOS_SELFHOST_ROOT}/bin/anyrc
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND} -E rm -rf
    ${ANYOS_SELFHOST_ROOT}/bin/acargo/target
    ${ANYOS_SELFHOST_ROOT}/bin/anyrc/target
    ${ANYOS_SELFHOST_ROOT}/libs/anyrc/target
    ${ANYOS_SELFHOST_ROOT}/libs/stdlib/target
    ${ANYOS_SELFHOST_ROOT}/libs/libstd/target
    ${ANYOS_SELFHOST_ROOT}/libs/libheap/target
    ${ANYOS_SELFHOST_ROOT}/libs/dynlink/target
    ${ANYOS_SELFHOST_ROOT}/libs/libcorevm_client/target
    ${ANYOS_SELFHOST_ROOT}/libs/libhttp_client/target
    ${ANYOS_SELFHOST_ROOT}/libs/libzip_client/target
  COMMAND ${CMAKE_COMMAND} -E touch ${ANYOS_SELFHOST_ROOT}/.stamp
  DEPENDS
    ${CMAKE_SOURCE_DIR}/Cargo.toml
    ${CMAKE_SOURCE_DIR}/Cargo.lock
    ${CMAKE_SOURCE_DIR}/VERSION
    ${ANYOS_SELFHOST_ANYRC_SRCS}
  COMMENT "Installing Rust self-hosting sources to sysroot"
)
set(SELFHOST_SYSROOT_DEPS ${ANYOS_SELFHOST_ROOT}/.stamp)
set(ISO_SYSROOT_DEPS ${ANYOS_SELFHOST_ROOT}/.stamp)

set(ANYOS_SOURCE_MIRROR_ROOT "${SYSROOT_DIR}/Libraries/sources/anyos")
file(GLOB_RECURSE ANYOS_SOURCE_MIRROR_DEPS CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/bin/*/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/bin/*/Cargo.lock"
  "${CMAKE_SOURCE_DIR}/bin/*/build.rs"
  "${CMAKE_SOURCE_DIR}/bin/*/src/*"
  "${CMAKE_SOURCE_DIR}/libs/anyrc/*"
  "${CMAKE_SOURCE_DIR}/libs/libwifi/*"
  "${CMAKE_SOURCE_DIR}/drivers/network/wifi/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libgpu_abi/*"
  "${CMAKE_SOURCE_DIR}/libs/libinfer/*"
  "${CMAKE_SOURCE_DIR}/libs/libai/*"
  "${CMAKE_SOURCE_DIR}/libs/libhttps/*"
  "${CMAKE_SOURCE_DIR}/libs/libmcp/*"
  "${CMAKE_SOURCE_DIR}/libs/stdlib/*"
  "${CMAKE_SOURCE_DIR}/libs/libstd/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/libs/libstd/Cargo.lock"
  "${CMAKE_SOURCE_DIR}/libs/libstd/src/*"
  "${CMAKE_SOURCE_DIR}/libs/libheap/*"
  "${CMAKE_SOURCE_DIR}/libs/libuserdirs/*"
  "${CMAKE_SOURCE_DIR}/libs/dynlink/*"
  "${CMAKE_SOURCE_DIR}/libs/libcorevm_client/*"
  "${CMAKE_SOURCE_DIR}/libs/libhttp_client/*"
  "${CMAKE_SOURCE_DIR}/libs/libnode/*"
  "${CMAKE_SOURCE_DIR}/libs/libuv/*"
  "${CMAKE_SOURCE_DIR}/libs/libzip_client/*"
)

add_custom_command(
  OUTPUT ${ANYOS_SOURCE_MIRROR_ROOT}/.stamp
  COMMAND ${CMAKE_COMMAND} -E make_directory ${ANYOS_SOURCE_MIRROR_ROOT}
  COMMAND ${CMAKE_COMMAND} -E make_directory ${ANYOS_SOURCE_MIRROR_ROOT}/libs
  COMMAND ${CMAKE_COMMAND} -E make_directory ${ANYOS_SOURCE_MIRROR_ROOT}/docs
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    ${CMAKE_SOURCE_DIR}/Cargo.toml
    ${ANYOS_SOURCE_MIRROR_ROOT}/Cargo.toml
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    ${CMAKE_SOURCE_DIR}/Cargo.lock
    ${ANYOS_SOURCE_MIRROR_ROOT}/Cargo.lock
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    ${CMAKE_SOURCE_DIR}/VERSION
    ${ANYOS_SOURCE_MIRROR_ROOT}/VERSION
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/bin
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/bin
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/anyrc
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/anyrc
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libwifi
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libwifi
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/drivers/network/wifi
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/drivers/network/wifi
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libgpu_abi
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libgpu_abi
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libinfer
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libinfer
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libai
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libai
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libhttps
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libhttps
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libmcp
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libmcp
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/stdlib
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/stdlib
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libstd
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libstd
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libheap
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libheap
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libuserdirs
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libuserdirs
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/dynlink
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/dynlink
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libcorevm_client
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libcorevm_client
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libhttp_client
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libhttp_client
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libnode
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libnode
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libuv
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libuv
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND}
    -DSRC=${CMAKE_SOURCE_DIR}/libs/libzip_client
    -DDST=${ANYOS_SOURCE_MIRROR_ROOT}/libs/libzip_client
    -P ${FILTERED_COPY_SCRIPT}
  COMMAND ${CMAKE_COMMAND} -E rm -rf
    ${ANYOS_SOURCE_MIRROR_ROOT}/bin/acargo/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/bin/anyrc/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/anyrc/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/stdlib/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/libstd/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/libheap/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/dynlink/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/libcorevm_client/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/libhttp_client/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/libnode/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/libuv/target
    ${ANYOS_SOURCE_MIRROR_ROOT}/libs/libzip_client/target
  COMMAND ${CMAKE_COMMAND} -E remove -f
    ${ANYOS_SOURCE_MIRROR_ROOT}/bin/git/bearssl_stream.o
    ${ANYOS_SOURCE_MIRROR_ROOT}/bin/git/main.o
    ${ANYOS_SOURCE_MIRROR_ROOT}/bin/git/git.elf
    ${ANYOS_SOURCE_MIRROR_ROOT}/bin/make/make.o
    ${ANYOS_SOURCE_MIRROR_ROOT}/bin/make/make.elf
  COMMAND ${CMAKE_COMMAND} -E touch ${ANYOS_SOURCE_MIRROR_ROOT}/.stamp
  DEPENDS
    ${CMAKE_SOURCE_DIR}/Cargo.toml
    ${CMAKE_SOURCE_DIR}/Cargo.lock
    ${CMAKE_SOURCE_DIR}/VERSION
    ${ANYOS_SOURCE_MIRROR_DEPS}
  COMMENT "Installing anyOS sample sources to /Libraries/sources/anyos"
)
set(SELFHOST_SYSROOT_DEPS
  ${SELFHOST_SYSROOT_DEPS}
  ${ANYOS_SOURCE_MIRROR_ROOT}/.stamp
)

# Shared target directory for all user-space Rust programs.
set(USER_TARGET_DIR "${CMAKE_BINARY_DIR}/user-target")

# Standard library dependencies (used by DLLs/shared libs that still build individually).
# What else a program is made of stands in the list that cargo writes, see DEPFILE.
file(GLOB_RECURSE STDLIB_RS CONFIGURE_DEPENDS ${CMAKE_SOURCE_DIR}/libs/stdlib/src/*.rs)
set(STDLIB_DEPS
  ${CMAKE_SOURCE_DIR}/libs/stdlib/Cargo.toml
  ${STDLIB_RS}
  ${CMAKE_SOURCE_DIR}/libs/stdlib/link.ld
  ${CMAKE_SOURCE_DIR}/libs/libheap/Cargo.toml
  ${CMAKE_SOURCE_DIR}/libs/libheap/src/lib.rs
  ${CMAKE_SOURCE_DIR}/libs/libuserdirs/Cargo.toml
  ${USER_TARGET_JSON}
)

# ============================================================
# Workspace build — compiles ALL user-space programs in parallel
# ============================================================
# Instead of 100+ individual cargo build calls (serialized by Cargo's
# target-dir lockfile), one workspace build lets Cargo parallelize
# compilation across all CPU cores.

file(GLOB_RECURSE _GPU_API CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/libs/libgpu/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libgpu/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/libs/libsyscall/src/*.rs"
)
# Programs reach libraries through each other. Naming them one by one left
# 32 out, and images kept the old code. Cargo knows what it has to rebuild.
file(GLOB_RECURSE _WS_RS CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/libs/*/src/*.rs"
  "${CMAKE_SOURCE_DIR}/bin/*/src/*.rs"
  "${CMAKE_SOURCE_DIR}/apps/*/src/*.rs"
  "${CMAKE_SOURCE_DIR}/apps/anycode/extension-host/*.js" "${CMAKE_SOURCE_DIR}/apps/anycode/extension-host/*.py" "${CMAKE_SOURCE_DIR}/apps/anycode/extension-host/*.sh"
  "${CMAKE_SOURCE_DIR}/apps/anycode/extension-host/*.c" "${CMAKE_SOURCE_DIR}/apps/anycode/extension-host/*.gradle" "${CMAKE_SOURCE_DIR}/apps/anycode/extension-host/*.sed"
  "${CMAKE_SOURCE_DIR}/libs/libgl/src/rasterizer/terrain.glsl"
  "${CMAKE_SOURCE_DIR}/libs/libwxecore/build.rs"
  "${CMAKE_SOURCE_DIR}/libs/libwxecore/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libwxecore/routes/*.txt"
  "${CMAKE_SOURCE_DIR}/kernel/src/drivers/input/layout/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libwxecore/msvcrt.asm"
  "${CMAKE_SOURCE_DIR}/libs/libwxecore/win32/*.asm"
  "${CMAKE_SOURCE_DIR}/libs/libwxecore/*.h"
  "${CMAKE_SOURCE_DIR}/libs/libwxecore/win32/build.rs"
  "${CMAKE_SOURCE_DIR}/libs/libwxecore/*.c"
  "${CMAKE_SOURCE_DIR}/libs/libhttps/build.rs"
  "${CMAKE_SOURCE_DIR}/libs/libhttps/https.c"
  "${CMAKE_SOURCE_DIR}/libs/libwifi/src/*"
  "${CMAKE_SOURCE_DIR}/drivers/network/wifi/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libwifi/build.rs"
  "${CMAKE_SOURCE_DIR}/system/*/src/*.rs"
  "${CMAKE_SOURCE_DIR}/system/daemons/*/src/*.rs"
  "${CMAKE_SOURCE_DIR}/system/daemons/rdpd/tls.c"
  "${CMAKE_SOURCE_DIR}/system/daemons/domain-sync/tls.c"
  "${CMAKE_SOURCE_DIR}/apps/rdpclient/tls.c"
  "${CMAKE_SOURCE_DIR}/third_party/bearssl/inc/*.h"
  "${CMAKE_SOURCE_DIR}/third_party/bearssl/src/*.c"
  "${CMAKE_SOURCE_DIR}/system/compositor/*/src/*.rs"
  "${CMAKE_SOURCE_DIR}/system/utilities/*/src/*.rs"
  "${CMAKE_SOURCE_DIR}/system/compositor/compositor/src/*.rs"
  "${CMAKE_SOURCE_DIR}/system/compositor/compositor/src/*.frag"
  "${CMAKE_SOURCE_DIR}/system/compositor/compositor/src/*.vert"
  "${CMAKE_SOURCE_DIR}/libs/libgl/src/compile_shaders.rs"
  "${CMAKE_SOURCE_DIR}/system/compositor/compositor/shader.rs"
  "${CMAKE_SOURCE_DIR}/libs/libgl/src/compiler/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libgl/src/types.rs"
)
file(GLOB _WS_TOMLS CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/libs/*/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/bin/*/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/apps/*/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/system/*/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/system/daemons/*/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/system/compositor/*/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/system/utilities/*/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/system/compositor/compositor/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/libs/libgl/shader-build/Cargo.toml"
)
file(GLOB _WS_BUILD_RS CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/bin/*/build.rs"
  "${CMAKE_SOURCE_DIR}/apps/*/build.rs"
  "${CMAKE_SOURCE_DIR}/system/*/build.rs"
  "${CMAKE_SOURCE_DIR}/system/daemons/*/build.rs"
  "${CMAKE_SOURCE_DIR}/system/compositor/*/build.rs"
  "${CMAKE_SOURCE_DIR}/system/utilities/*/build.rs"
  "${CMAKE_SOURCE_DIR}/system/compositor/compositor/build.rs"
)

list(APPEND _WS_RS "${CMAKE_SOURCE_DIR}/apps/contacts/mcp.json" ${_GPU_API} "${CMAKE_SOURCE_DIR}/bin/sysupdate/src/release.modulus")
# Store and mxe embed these inputs at compile time. The runtime tables
# copied by store-data below do not need a workspace rebuild.
list(APPEND _WS_RS
  "${CMAKE_SOURCE_DIR}/libs/libmxecore/catalog.tsv"
  "${CMAKE_SOURCE_DIR}/libs/libmsstore/winget/catalog.tsv"
  "${CMAKE_SOURCE_DIR}/apps/store/android-categories.tsv"
  "${CMAKE_SOURCE_DIR}/apps/store/debian-companions.tsv"
  "${CMAKE_SOURCE_DIR}/apps/store/debian-icons.tsv"
  "${CMAKE_SOURCE_DIR}/apps/store/vendor-icons.tsv"
  "${CMAKE_SOURCE_DIR}/assets/screenshots/anyos-blender-cycles.png")
# The certificate tool embeds its CA bundle and compiles a defensive C adapter.
list(APPEND _WS_RS
  "${CMAKE_SOURCE_DIR}/apps/anysonar/cert_validate.c"
  "${CMAKE_SOURCE_DIR}/apps/anysonar/runtime_string.c"
  "${CMAKE_SOURCE_DIR}/apps/anysonar/resources/ca-certificates.crt")
set(WORKSPACE_STAMP "${USER_TARGET_DIR}/.workspace-stamp")

# Optional features for workspace build
set(_WS_FEATURES "")
if(ANYOS_DEBUG_SURF)
  set(_WS_FEATURES "--features;surf/debug_surf")
endif()

# Architecture-specific workspace exclusions
set(_WS_EXCLUDES "--exclude;anyos_kernel")
if(ANYOS_ARCH STREQUAL "arm64")
  # surf/libhttp TLS now pure Rust (libtls), but libhttp .so build is x86_64-only for now
  list(APPEND _WS_EXCLUDES "--exclude;surf")
endif()
option(ANYOS_WEB_VIEW "Include the service that shows web pages for other systems' programs" ON)
if(NOT ANYOS_WEB_VIEW)
  list(APPEND _WS_EXCLUDES "--exclude;webview")
endif()

add_custom_command(
  OUTPUT ${WORKSPACE_STAMP}
  COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings" "ANYOS_VERSION=${ANYOS_VERSION}"
    ${CARGO_EXECUTABLE} build --workspace
    ${_WS_EXCLUDES}
    --release --quiet
    --target ${USER_TARGET_JSON}
    --target-dir ${USER_TARGET_DIR}
    ${ANYOS_BUILD_STD_ARGS}
    ${_WS_FEATURES}
  COMMAND ${CMAKE_COMMAND} -E touch ${WORKSPACE_STAMP}
  DEPENDS
    ${CMAKE_SOURCE_DIR}/Cargo.toml
    ${USER_TARGET_JSON}
    ${_WS_TOMLS}
    ${_WS_BUILD_RS}
    ${_WS_RS}
    ${STDLIB_DEPS}
  WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
  COMMENT "Building all user-space programs (cargo workspace, parallel)"
)

# ============================================================
# ELF-to-flat-binary conversion helpers (post-workspace-build)
# ============================================================
# These functions only perform the anyelf ELF -> flat binary conversion.
# The actual Rust compilation is handled by the workspace build above.

function(add_rust_user_program NAME)
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/System/bin/${NAME}
    COMMAND ${ANYELF_EXECUTABLE} bin
      ${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/${NAME}.elf
      ${SYSROOT_DIR}/System/bin/${NAME}
    DEPENDS ${WORKSPACE_STAMP} ${ANYELF_EXECUTABLE}
    COMMENT "Converting ${NAME} ELF to flat binary"
  )
  set(RUST_USER_BINS ${RUST_USER_BINS} ${SYSROOT_DIR}/System/bin/${NAME} PARENT_SCOPE)
endfunction()

function(add_rust_user_program_as NAME ARTIFACT)
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/System/bin/${NAME}
    COMMAND ${ANYELF_EXECUTABLE} bin
      ${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/${ARTIFACT}.elf
      ${SYSROOT_DIR}/System/bin/${NAME}
    DEPENDS ${WORKSPACE_STAMP} ${ANYELF_EXECUTABLE}
    COMMENT "Converting ${ARTIFACT} ELF to flat binary as ${NAME}"
  )
  set(RUST_USER_BINS ${RUST_USER_BINS} ${SYSROOT_DIR}/System/bin/${NAME} PARENT_SCOPE)
endfunction()

function(add_rust_system_program NAME)
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/System/${NAME}
    COMMAND ${ANYELF_EXECUTABLE} bin
      ${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/${NAME}.elf
      ${SYSROOT_DIR}/System/${NAME}
    DEPENDS ${WORKSPACE_STAMP} ${ANYELF_EXECUTABLE}
    COMMENT "Converting ${NAME} ELF to flat binary"
  )
  set(SYSTEM_BINS ${SYSTEM_BINS} ${SYSROOT_DIR}/System/${NAME} PARENT_SCOPE)
endfunction()

function(add_rust_sbin_program NAME)
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/System/sbin/${NAME}
    COMMAND ${ANYELF_EXECUTABLE} bin
      ${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/${NAME}.elf
      ${SYSROOT_DIR}/System/sbin/${NAME}
    DEPENDS ${WORKSPACE_STAMP} ${ANYELF_EXECUTABLE}
    COMMENT "Converting ${NAME} ELF to flat binary (sbin)"
  )
  set(RUST_USER_BINS ${RUST_USER_BINS} ${SYSROOT_DIR}/System/sbin/${NAME} PARENT_SCOPE)
endfunction()

# .app bundles (placed in /Applications/{DISPLAY_NAME}.app/ or a subfolder)
# Uses mkappbundle for validated bundling with ELF auto-conversion via anyelf.
# Record the configured bundles rather than scanning a possibly stale sysroot.
# Keep the host paths out of the inventory, including for out-of-tree builds.
function(record_mcp_bundle NAME SRC_DIR APP_DIR)
  file(RELATIVE_PATH _source "${CMAKE_SOURCE_DIR}" "${SRC_DIR}")
  file(RELATIVE_PATH _bundle "${SYSROOT_DIR}" "${APP_DIR}")
  set_property(GLOBAL APPEND_STRING PROPERTY ANYOS_MCP_BUNDLES
    "${NAME}\t${_source}\t/${_bundle}\n")
endfunction()

function(add_app_in_folder NAME SRC_DIR DISPLAY_NAME SUBDIR)
  if("${SUBDIR}" STREQUAL "")
    set(APP_DIR "${SYSROOT_DIR}/Applications/${DISPLAY_NAME}.app")
  else()
    set(APP_DIR "${SYSROOT_DIR}/Applications/${SUBDIR}/${DISPLAY_NAME}.app")
  endif()
  record_mcp_bundle("${NAME}" "${SRC_DIR}" "${APP_DIR}")
  add_app_bundle(${NAME} ${SRC_DIR} "${DISPLAY_NAME}" "${APP_DIR}")
  set(APP_BINS ${APP_BINS} PARENT_SCOPE)
endfunction()

# Package a bundle at any place, also outside the installed system.
function(add_app_bundle NAME SRC_DIR DISPLAY_NAME APP_DIR)
  get_filename_component(APP_PARENT "${APP_DIR}" DIRECTORY)
  set(ELF "${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/${NAME}.elf")
  # Collect mkappbundle arguments and dependencies
  set(_BUNDLE_ARGS
    -i "${SRC_DIR}/Info.conf"
    -e ${ELF}
    --anyelf-path ${ANYELF_EXECUTABLE}
    --version ${ANYOS_VERSION}
    -o "${APP_DIR}"
    --force
  )
  set(_BUNDLE_DEPS ${WORKSPACE_STAMP} "${SRC_DIR}/Info.conf" ${ANYELF_EXECUTABLE} ${MKAPPBUNDLE_EXECUTABLE})
  if(EXISTS "${SRC_DIR}/Icon.ico")
    list(APPEND _BUNDLE_ARGS -c "${SRC_DIR}/Icon.ico")
    list(APPEND _BUNDLE_DEPS "${SRC_DIR}/Icon.ico")
  endif()
  foreach(_RESDIR syntax resources assets)
    if(IS_DIRECTORY "${SRC_DIR}/${_RESDIR}")
      list(APPEND _BUNDLE_ARGS -r "${SRC_DIR}/${_RESDIR}")
      file(GLOB_RECURSE _RES_FILES "${SRC_DIR}/${_RESDIR}/*")
      list(APPEND _BUNDLE_DEPS ${_RES_FILES})
    endif()
  endforeach()
  # Copy extra resource files (e.g. build.conf)
  if(EXISTS "${SRC_DIR}/build.conf")
    list(APPEND _BUNDLE_ARGS -r "${SRC_DIR}/build.conf")
    list(APPEND _BUNDLE_DEPS "${SRC_DIR}/build.conf")
  endif()
  # Resources made by the build: <name>_RESOURCES are files or folders for the
  # bundle, <name>_RESOURCE_DEPS the files they consist of.
  foreach(_RES ${${NAME}_RESOURCES})
    list(APPEND _BUNDLE_ARGS -r "${_RES}")
  endforeach()
  list(APPEND _BUNDLE_DEPS ${${NAME}_RESOURCE_DEPS})
  add_custom_command(
    OUTPUT "${APP_DIR}/${DISPLAY_NAME}"
    COMMAND ${CMAKE_COMMAND} -E rm -rf "${APP_DIR}"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${APP_PARENT}"
    COMMAND ${MKAPPBUNDLE_EXECUTABLE} ${_BUNDLE_ARGS}
    DEPENDS ${_BUNDLE_DEPS}
    COMMENT "Packaging ${DISPLAY_NAME}.app (mkappbundle)"
    COMMAND_EXPAND_LISTS
    VERBATIM
  )
  set(APP_BINS ${APP_BINS} "${APP_DIR}/${DISPLAY_NAME}" PARENT_SCOPE)
endfunction()

function(add_app NAME SRC_DIR DISPLAY_NAME)
  add_app_in_folder(${NAME} ${SRC_DIR} "${DISPLAY_NAME}" "")
  set(APP_BINS ${APP_BINS} PARENT_SCOPE)
endfunction()

# System .app bundles (placed in /System/{DISPLAY_NAME}.app/ — no capability prompts)
function(add_system_app NAME SRC_DIR DISPLAY_NAME)
  set(APP_DIR "${SYSROOT_DIR}/System/${DISPLAY_NAME}.app")
  record_mcp_bundle("${NAME}" "${SRC_DIR}" "${APP_DIR}")
  set(ELF "${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/${NAME}.elf")
  set(_BUNDLE_ARGS
    -i "${SRC_DIR}/Info.conf"
    -e ${ELF}
    --anyelf-path ${ANYELF_EXECUTABLE}
    --version ${ANYOS_VERSION}
    -o "${APP_DIR}"
    --force
  )
  set(_BUNDLE_DEPS ${WORKSPACE_STAMP} "${SRC_DIR}/Info.conf" ${ANYELF_EXECUTABLE} ${MKAPPBUNDLE_EXECUTABLE})
  if(EXISTS "${SRC_DIR}/Icon.ico")
    list(APPEND _BUNDLE_ARGS -c "${SRC_DIR}/Icon.ico")
    list(APPEND _BUNDLE_DEPS "${SRC_DIR}/Icon.ico")
  endif()
  foreach(_RESDIR syntax resources assets)
    if(IS_DIRECTORY "${SRC_DIR}/${_RESDIR}")
      list(APPEND _BUNDLE_ARGS -r "${SRC_DIR}/${_RESDIR}")
      file(GLOB_RECURSE _RES_FILES "${SRC_DIR}/${_RESDIR}/*")
      list(APPEND _BUNDLE_DEPS ${_RES_FILES})
    endif()
  endforeach()
  if(EXISTS "${SRC_DIR}/build.conf")
    list(APPEND _BUNDLE_ARGS -r "${SRC_DIR}/build.conf")
    list(APPEND _BUNDLE_DEPS "${SRC_DIR}/build.conf")
  endif()
  add_custom_command(
    OUTPUT "${APP_DIR}/${DISPLAY_NAME}"
    COMMAND ${CMAKE_COMMAND} -E rm -rf "${APP_DIR}"
    COMMAND ${MKAPPBUNDLE_EXECUTABLE} ${_BUNDLE_ARGS}
    DEPENDS ${_BUNDLE_DEPS}
    COMMENT "Packaging ${DISPLAY_NAME}.app → /System/ (mkappbundle)"
    COMMAND_EXPAND_LISTS
    VERBATIM
  )
  set(SYSTEM_BINS ${SYSTEM_BINS} "${APP_DIR}/${DISPLAY_NAME}" PARENT_SCOPE)
endfunction()

# Variant for DLLs (placed in /Libraries/)
# DLLs use custom link.ld scripts, so they share their own target dir
# (separate from user programs to avoid linker script conflicts).
set(DLL_TARGET_DIR "${CMAKE_BINARY_DIR}/dll-target")
function(add_dll NAME SRC_DIR)
  set(DLL_ELF "${DLL_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/${NAME}.elf")
  file(GLOB_RECURSE _DLL_RS CONFIGURE_DEPENDS "${SRC_DIR}/src/*.rs")
  add_custom_command(
    OUTPUT ${DLL_ELF}
    COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
      ${CARGO_EXECUTABLE} build --release --quiet
      --manifest-path ${SRC_DIR}/Cargo.toml
      --target ${USER_TARGET_JSON}
      --target-dir ${DLL_TARGET_DIR}
      ${ANYOS_BUILD_STD_ARGS}
    DEPENDS
      ${SRC_DIR}/Cargo.toml
      ${SRC_DIR}/build.rs
      ${_DLL_RS}
      ${SRC_DIR}/link.ld
      ${USER_TARGET_JSON}
    DEPFILE "${DLL_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/${NAME}.d"
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    COMMENT "Building DLL: ${NAME}"
  )
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/Libraries/${NAME}.dlib
    COMMAND ${ANYELF_EXECUTABLE} dlib
      ${DLL_ELF}
      ${SYSROOT_DIR}/Libraries/${NAME}.dlib
    DEPENDS ${DLL_ELF} ${ANYELF_EXECUTABLE}
    COMMENT "Converting ${NAME} ELF to DLIB v3"
  )
  set(DLL_BINS ${DLL_BINS} ${SYSROOT_DIR}/Libraries/${NAME}.dlib PARENT_SCOPE)
endfunction()

# Variant for loadable kernel drivers (.ddv bundles in /System/Drivers/{CATEGORY}/)
# Builds with kernel target (Ring 0), converts to KDRV format via anyelf
function(add_driver NAME SRC_DIR DISPLAY_NAME CATEGORY)
  set(DDV_DIR "${SYSROOT_DIR}/System/Drivers/${CATEGORY}/${DISPLAY_NAME}.ddv")
  set(DRV_ELF "${CMAKE_BINARY_DIR}/drivers/${NAME}/${KERNEL_TARGET_TRIPLE}/release/${NAME}.elf")
  file(GLOB_RECURSE _DRV_RS CONFIGURE_DEPENDS "${SRC_DIR}/src/*.rs")
  add_custom_command(
    OUTPUT ${DRV_ELF}
    COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
      ${CARGO_EXECUTABLE} build --release --quiet
      --manifest-path ${SRC_DIR}/Cargo.toml
      --target ${KERNEL_TARGET_JSON}
      --target-dir ${CMAKE_BINARY_DIR}/drivers/${NAME}
      ${ANYOS_BUILD_STD_ARGS}
    DEPENDS
      ${SRC_DIR}/Cargo.toml
      ${_DRV_RS}
      ${KERNEL_TARGET_JSON}
    DEPFILE "${CMAKE_BINARY_DIR}/drivers/${NAME}/${KERNEL_TARGET_TRIPLE}/release/${NAME}.d"
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    COMMENT "Building driver: ${DISPLAY_NAME}"
  )
  add_custom_command(
    OUTPUT "${DDV_DIR}/${DISPLAY_NAME}"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${DDV_DIR}"
    COMMAND ${ANYELF_EXECUTABLE} kdrv
      ${DRV_ELF}
      "${DDV_DIR}/${DISPLAY_NAME}"
    COMMAND ${CMAKE_COMMAND} -E copy "${SRC_DIR}/Info.conf" "${DDV_DIR}/Info.conf"
    DEPENDS ${DRV_ELF} "${SRC_DIR}/Info.conf" ${ANYELF_EXECUTABLE}
    COMMENT "Packaging ${DISPLAY_NAME}.ddv"
  )
  set(DRIVER_BINS ${DRIVER_BINS} "${DDV_DIR}/${DISPLAY_NAME}" PARENT_SCOPE)
endfunction()

set(DRIVER_BINS "")
# add_driver(example_drv ${CMAKE_SOURCE_DIR}/drivers/example "Example Driver" "network")

set(DLL_BINS "")
include("${CMAKE_SOURCE_DIR}/cmake/Video.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/Direct3D9.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/Direct3D11.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/Direct3D11x32.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/Direct3D9x64.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/Direct3D12.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/Direct3DCompiler.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/VulkanLoader.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/OpenGL.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/GraphicsService.cmake")
include("${CMAKE_SOURCE_DIR}/cmake/WindowsGraphicsService.cmake")
add_dll(uisys ${CMAKE_SOURCE_DIR}/libs/uisys)
add_dll(libimage ${CMAKE_SOURCE_DIR}/libs/libimage)
add_dll(librender ${CMAKE_SOURCE_DIR}/libs/librender)
add_dll(libcompositor ${CMAKE_SOURCE_DIR}/libs/libcompositor)

# Shared libraries (.so) — built via Cargo -> .a -> anyld -> ET_DYN .so
# These use -Z build-std so they share a separate target dir from user programs.
set(SHLIB_TARGET_DIR "${CMAKE_BINARY_DIR}/shlib-target")
function(add_shared_lib NAME SRC_DIR)
  set(LIB_A "${SHLIB_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/lib${NAME}.a")
  set(LIB_D "${SHLIB_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/lib${NAME}.d")
  set(LIB_SO "${CMAKE_BINARY_DIR}/shlib/${NAME}.so")
  file(GLOB_RECURSE _SL_RS CONFIGURE_DEPENDS "${SRC_DIR}/src/*.rs")
  if(NAME STREQUAL "libgl")
    list(APPEND _SL_RS ${_GPU_API} "${SRC_DIR}/src/rasterizer/terrain.glsl")
  endif()
  # Step 1: Cargo -> static archive (.a)
  add_custom_command(
    OUTPUT ${LIB_A}
    COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
      ${CARGO_EXECUTABLE} build --release --quiet
      --manifest-path ${SRC_DIR}/Cargo.toml
      --target ${USER_TARGET_JSON}
      --target-dir ${SHLIB_TARGET_DIR}
      ${ANYOS_BUILD_STD_ARGS}
    DEPENDS
      ${SRC_DIR}/Cargo.toml
      ${_SL_RS}
      ${ARGN}
      ${USER_TARGET_JSON}
    DEPFILE ${LIB_D}
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    COMMENT "Building shared library: ${NAME} (Cargo)"
  )
  # Step 2: anyld -> .so (ET_DYN shared object, base=0 for dynamic loading)
  add_custom_command(
    OUTPUT ${LIB_SO}
    COMMAND ${ANYLD_EXECUTABLE} -q
      -o ${LIB_SO}
      -e ${SRC_DIR}/exports.def
      ${LIB_A}
    DEPENDS ${LIB_A} ${SRC_DIR}/exports.def ${ANYLD_EXECUTABLE}
    COMMENT "Linking ${NAME}.so (anyld)"
  )
  # Step 3: Copy to sysroot
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/Libraries/${NAME}.so
    COMMAND ${CMAKE_COMMAND} -E copy ${LIB_SO} ${SYSROOT_DIR}/Libraries/${NAME}.so
    DEPENDS ${LIB_SO}
    COMMENT "Installing ${NAME}.so to sysroot"
  )
  set(DLL_BINS ${DLL_BINS} ${SYSROOT_DIR}/Libraries/${NAME}.so PARENT_SCOPE)
endfunction()

function(add_shared_lib_from_manifest NAME MANIFEST_DIR EXPORTS_DIR SOURCE_DIR)
  set(LIB_A "${SHLIB_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/lib${NAME}.a")
  set(LIB_D "${SHLIB_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/lib${NAME}.d")
  set(LIB_SO "${CMAKE_BINARY_DIR}/shlib/${NAME}.so")
  file(GLOB_RECURSE _SL_RS CONFIGURE_DEPENDS "${SOURCE_DIR}/src/*.rs")
  add_custom_command(
    OUTPUT ${LIB_A}
    COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
      ${CARGO_EXECUTABLE} build --release --quiet
      --manifest-path ${MANIFEST_DIR}/Cargo.toml
      --target ${USER_TARGET_JSON}
      --target-dir ${SHLIB_TARGET_DIR}
      ${ANYOS_BUILD_STD_ARGS}
    DEPENDS
      ${MANIFEST_DIR}/Cargo.toml
      ${SOURCE_DIR}/Cargo.toml
      ${_SL_RS}
      ${USER_TARGET_JSON}
    DEPFILE ${LIB_D}
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    COMMENT "Building shared library: ${NAME} (Cargo)"
  )
  add_custom_command(
    OUTPUT ${LIB_SO}
    COMMAND ${ANYLD_EXECUTABLE} -q
      -o ${LIB_SO}
      -e ${EXPORTS_DIR}/exports.def
      ${LIB_A}
    DEPENDS ${LIB_A} ${EXPORTS_DIR}/exports.def ${ANYLD_EXECUTABLE}
    COMMENT "Linking ${NAME}.so (anyld)"
  )
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/Libraries/${NAME}.so
    COMMAND ${CMAKE_COMMAND} -E copy ${LIB_SO} ${SYSROOT_DIR}/Libraries/${NAME}.so
    DEPENDS ${LIB_SO}
    COMMENT "Installing ${NAME}.so to sysroot"
  )
  set(DLL_BINS ${DLL_BINS} ${SYSROOT_DIR}/Libraries/${NAME}.so PARENT_SCOPE)
endfunction()

# GPU drivers (.drv) — built like shared libs but installed to System/Drivers/gpu/
set(DRV_TARGET_DIR "${CMAKE_BINARY_DIR}/drv-target")
function(add_gpu_driver NAME SRC_DIR)
  set(LIB_A "${DRV_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/lib${NAME}.a")
  set(LIB_D "${DRV_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/lib${NAME}.d")
  set(DRV_FILE "${CMAKE_BINARY_DIR}/drivers/${NAME}.drv")
  file(GLOB_RECURSE _DRV_RS CONFIGURE_DEPENDS "${SRC_DIR}/src/*.rs")
  # Step 1: Cargo -> static archive (.a)
  add_custom_command(
    OUTPUT ${LIB_A}
    COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
      ${CARGO_EXECUTABLE} build --release --quiet
      --manifest-path ${SRC_DIR}/Cargo.toml
      --target ${USER_TARGET_JSON}
      --target-dir ${DRV_TARGET_DIR}
      ${ANYOS_BUILD_STD_ARGS}
    DEPENDS
      ${SRC_DIR}/Cargo.toml
      ${_GPU_API}
      ${_DRV_RS}
      ${USER_TARGET_JSON}
    DEPFILE ${LIB_D}
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    COMMENT "Building GPU driver: ${NAME} (Cargo)"
  )
  # Step 2: anyld -> .drv (ET_DYN shared object)
  add_custom_command(
    OUTPUT ${DRV_FILE}
    COMMAND ${ANYLD_EXECUTABLE} -q
      -o ${DRV_FILE}
      -e ${SRC_DIR}/exports.def
      ${LIB_A}
    DEPENDS ${LIB_A} ${SRC_DIR}/exports.def ${ANYLD_EXECUTABLE}
    COMMENT "Linking ${NAME}.drv (anyld)"
  )
  # Step 3: Copy to sysroot
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/System/Drivers/gpu/${NAME}.drv
    COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/Drivers/gpu
    COMMAND ${CMAKE_COMMAND} -E copy ${DRV_FILE} ${SYSROOT_DIR}/System/Drivers/gpu/${NAME}.drv
    DEPENDS ${DRV_FILE}
    COMMENT "Installing ${NAME}.drv to sysroot"
  )
  set(DLL_BINS ${DLL_BINS} ${SYSROOT_DIR}/System/Drivers/gpu/${NAME}.drv PARENT_SCOPE)
endfunction()

# GPU drivers
add_gpu_driver(svga3d ${CMAKE_SOURCE_DIR}/drivers/gpu/svga3d)
add_gpu_driver(virgl ${CMAKE_SOURCE_DIR}/drivers/gpu/virgl)
add_gpu_driver(vulkan ${CMAKE_SOURCE_DIR}/drivers/gpu/vulkan)

# Its search uses the regular expressions of libjs
file(GLOB_RECURSE _REGEX_RS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/libs/libjs/src/regexp/*.rs")
add_shared_lib(libanyui ${CMAKE_SOURCE_DIR}/libs/libanyui ${_REGEX_RS}
  ${CMAKE_SOURCE_DIR}/libs/libregex/src/lib.rs ${CMAKE_SOURCE_DIR}/libs/libjs/src/regexp.rs
  ${CMAKE_SOURCE_DIR}/libs/libjs/src/text.rs ${CMAKE_SOURCE_DIR}/libs/libjs/src/units.rs)
add_shared_lib(libfont ${CMAKE_SOURCE_DIR}/libs/libfont)
# libdb links these syscall wrappers statically, including error decoding.
file(GLOB_RECURSE _DB_SYSCALL_DEPS CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/libs/libsyscall/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libsyscall/Cargo.toml")
add_shared_lib(libdb ${CMAKE_SOURCE_DIR}/libs/libdb ${_DB_SYSCALL_DEPS})
add_shared_lib_from_manifest(
  libzip
  ${CMAKE_SOURCE_DIR}/libs/libzip_so
  ${CMAKE_SOURCE_DIR}/libs/libzip
  ${CMAKE_SOURCE_DIR}/libs/libzip
)
add_shared_lib(libini ${CMAKE_SOURCE_DIR}/libs/libini)
add_shared_lib(libsvg ${CMAKE_SOURCE_DIR}/libs/libsvg)
add_shared_lib(libgl ${CMAKE_SOURCE_DIR}/libs/libgl)
add_shared_lib(libm ${CMAKE_SOURCE_DIR}/libs/libm)
add_shared_lib(libphysics ${CMAKE_SOURCE_DIR}/libs/libphysics)
# --- CoreVM (optional, loaded from git submodule at corevm/) ---
# libcorevm lives in its own repository. When the corevm submodule is checked
# out, the library and BIOS are built; otherwise they are silently skipped.
set(_COREVM_LIB_DIR "${CMAKE_SOURCE_DIR}/corevm/libs/libcorevm")
if(NOT ANYOS_ARCH STREQUAL "arm64" AND EXISTS "${_COREVM_LIB_DIR}/Cargo.toml")
  # Symlink the real anyOS crates into the corevm stubs directory so that
  # libcorevm's Cargo.toml resolves libheap/libsyscall to the real implementations.
  set(_STUBS_DIR "${CMAKE_SOURCE_DIR}/corevm/libs/stubs")
  foreach(_DEP libheap libsyscall)
    set(_STUB "${_STUBS_DIR}/${_DEP}")
    set(_REAL "${CMAKE_SOURCE_DIR}/libs/${_DEP}")
    if(EXISTS "${_REAL}" AND NOT IS_SYMLINK "${_STUB}")
      file(REMOVE_RECURSE "${_STUB}")
      execute_process(COMMAND ${CMAKE_COMMAND} -E create_symlink "${_REAL}" "${_STUB}")
    endif()
  endforeach()

  add_shared_lib(libcorevm ${_COREVM_LIB_DIR})

  # --- CoreVM BIOS (assembled with NASM, copied to sysroot) ---
  set(_COREVM_BIOS_DIR "${_COREVM_LIB_DIR}/bios")
  set(_COREVM_BIOS_BIN "${CMAKE_BINARY_DIR}/bios.bin")
  set(_COREVM_BIOS_SYSROOT "${SYSROOT_DIR}/Libraries/libcorevm/bios/bios.bin")
  file(GLOB _COREVM_BIOS_SRC "${_COREVM_BIOS_DIR}/*.asm")
  file(MAKE_DIRECTORY "${SYSROOT_DIR}/Libraries/libcorevm/bios")
  add_custom_command(
    OUTPUT ${_COREVM_BIOS_BIN}
    COMMAND nasm -f bin -I ${_COREVM_BIOS_DIR}/ -o ${_COREVM_BIOS_BIN} ${_COREVM_BIOS_DIR}/bios.asm
    DEPENDS ${_COREVM_BIOS_SRC}
    COMMENT "Assembling CoreVM BIOS"
  )
  add_custom_command(
    OUTPUT ${_COREVM_BIOS_SYSROOT}
    COMMAND ${CMAKE_COMMAND} -E copy ${_COREVM_BIOS_BIN} ${_COREVM_BIOS_SYSROOT}
    DEPENDS ${_COREVM_BIOS_BIN}
    COMMENT "Installing CoreVM BIOS to sysroot"
  )
  add_custom_target(corevm_bios ALL DEPENDS ${_COREVM_BIOS_SYSROOT})
elseif(NOT ANYOS_ARCH STREQUAL "arm64")
  message(STATUS "CoreVM submodule not found at corevm/ — skipping libcorevm and BIOS")
endif()

# --- libhttp (custom: TLS via libtls, pure Rust) ---
if(NOT ANYOS_ARCH STREQUAL "arm64")
  set(_LIBHTTP_SRC "${CMAKE_SOURCE_DIR}/libs/libhttp")
  set(_LIBHTTP_A "${SHLIB_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/liblibhttp.a")
  set(_LIBHTTP_SO "${CMAKE_BINARY_DIR}/shlib/libhttp.so")
  file(GLOB_RECURSE _LIBHTTP_RS CONFIGURE_DEPENDS "${_LIBHTTP_SRC}/src/*.rs")
  file(GLOB_RECURSE _LIBZIP_RS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/libs/libzip/src/*.rs")
  file(GLOB_RECURSE _LIBTLS_RS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/libs/libtls/src/*.rs")

  # Step 1: Cargo → static archive (.a) — libtls is built as a Cargo dependency
  add_custom_command(
    OUTPUT ${_LIBHTTP_A}
    COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
      ${CARGO_EXECUTABLE} build --release --quiet
      --manifest-path ${_LIBHTTP_SRC}/Cargo.toml
      --target ${USER_TARGET_JSON}
      --target-dir ${SHLIB_TARGET_DIR}
      ${ANYOS_BUILD_STD_ARGS}
    DEPENDS
      ${_LIBHTTP_SRC}/Cargo.toml
      ${_LIBHTTP_SRC}/build.rs
      ${_LIBHTTP_RS}
      ${CMAKE_SOURCE_DIR}/libs/libzip/Cargo.toml
      ${_LIBZIP_RS}
      ${_LIBTLS_RS}
      ${USER_TARGET_JSON}
    DEPFILE "${SHLIB_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/liblibhttp.d"
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
    COMMENT "Building shared library: libhttp (Cargo + libtls)"
  )

  # Step 2: anyld → .so (pure Rust, no external C libraries needed)
  add_custom_command(
    OUTPUT ${_LIBHTTP_SO}
    COMMAND ${ANYLD_EXECUTABLE} -q
      -o ${_LIBHTTP_SO}
      -e ${_LIBHTTP_SRC}/exports.def
      ${_LIBHTTP_A}
    DEPENDS ${_LIBHTTP_A}
      ${_LIBHTTP_SRC}/exports.def ${ANYLD_EXECUTABLE}
    COMMENT "Linking libhttp.so (anyld)"
  )

  # Step 3: Install to sysroot
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/Libraries/libhttp.so
    COMMAND ${CMAKE_COMMAND} -E copy ${_LIBHTTP_SO} ${SYSROOT_DIR}/Libraries/libhttp.so
    DEPENDS ${_LIBHTTP_SO}
    COMMENT "Installing libhttp.so to sysroot"
  )
  set(DLL_BINS ${DLL_BINS} ${SYSROOT_DIR}/Libraries/libhttp.so)
endif()

# ============================================================
# User programs (/System/bin/)
# ============================================================
set(RUST_USER_BINS "")
add_rust_user_program(ping)
add_rust_user_program(dhcp)
add_rust_user_program(dns)
add_rust_user_program(ls)
add_rust_user_program(cat)
add_rust_user_program(ifconfig)
add_rust_user_program(arp)
add_rust_user_program(sysinfo)
add_rust_user_program(gpuinfo)
add_rust_user_program(dmesg)
add_rust_user_program(driverctl)
add_rust_user_program(dbgserver)
add_rust_user_program(profiler)
add_rust_user_program(mkdir)
add_rust_user_program(rm)
add_rust_user_program(touch)
add_rust_user_program(cp)
add_rust_user_program(dd)
add_rust_user_program(mv)
add_rust_user_program(date)
add_rust_user_program(sleep)
add_rust_user_program(time)
add_rust_user_program(hostname)
add_rust_user_program(settingsctl)
add_rust_user_program(ftp)
add_rust_user_program(wget)
add_rust_user_program(curl)
add_rust_user_program(ssh)
add_rust_user_program(ssh-keygen)
add_rust_user_program(scp)
add_rust_user_program(sftp)
add_rust_user_program(speedtest)
add_rust_user_program(tcpstress)
add_rust_user_program(httpstress)
add_rust_user_program(lxediag)
add_rust_user_program(axe)
add_rust_user_program(axelaunch)
include("${CMAKE_SOURCE_DIR}/cmake/Android.cmake")
add_rust_user_program(vfsstress)
add_rust_user_program(kstress)
add_rust_user_program(play)
add_rust_user_program(print)
add_rust_user_program(pipes)
add_rust_user_program(devlist)
add_rust_user_program(echo)
add_rust_user_program(ps)
add_rust_user_program(top)
add_rust_user_program(htop)
add_rust_user_program(uictl)
add_rust_user_program(kill)
add_rust_user_program(killall)
add_rust_user_program(reboot)
add_rust_user_program(nice)
add_rust_user_program(free)
add_rust_user_program(uptime)
add_rust_user_program(uname)
add_rust_user_program(pwd)
add_rust_user_program(wc)
add_rust_user_program(hexdump)
add_rust_user_program(head)
add_rust_user_program(tail)
add_rust_user_program(more)
add_rust_user_program(clear)
add_rust_user_program(env)
add_rust_user_program(grep)
add_rust_user_program(find)
add_rust_user_program(sort)
add_rust_user_program(sync)
add_rust_user_program(uniq)
add_rust_user_program(rev)
add_rust_user_program(stat)
add_rust_user_program(versions)
add_rust_user_program(ln)
add_rust_user_program(readlink)
add_rust_user_program(df)
add_rust_user_program(du)
add_rust_user_program(cal)
add_rust_user_program(seq)
add_rust_user_program(yes)
add_rust_user_program(whoami)
add_rust_user_program(id)
add_rust_user_program(which)
add_rust_user_program(strings)
add_rust_user_program(base64)
add_rust_user_program(xxd)
add_rust_user_program(set)
add_rust_user_program(export)
add_rust_user_program(mount)
add_rust_user_program(umount)
add_rust_user_program(eject)
add_rust_user_program(swapon)
add_rust_user_program(livedata)
add_rust_user_program(swapoff)
add_rust_user_program(open)
add_rust_user_program(listuser)
add_rust_user_program(listgroups)
add_rust_user_program(chmod)
add_rust_user_program(chown)
add_rust_user_program(su)
add_rust_user_program(sudo)
add_rust_user_program(echoserver)
add_rust_user_program(wifi)
add_rust_user_program(ai)
include("${CMAKE_SOURCE_DIR}/cmake/McpModel.cmake")
add_rust_user_program_as(anymail-mcp anymailmcp)
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/Library/Models")
foreach(_model_asset stories260K.gguf README.txt)
  configure_file("${CMAKE_SOURCE_DIR}/sysroot/System/Library/Models/${_model_asset}"
                 "${SYSROOT_DIR}/System/Library/Models/${_model_asset}" COPYONLY)
endforeach()
add_rust_user_program(netstat)
add_rust_user_program(route)
add_rust_user_program(dcpdump)
add_rust_user_program(logd)
add_rust_user_program(ami)
add_rust_user_program(vi)
add_rust_user_program(crond)
add_rust_user_program(crontab)
add_rust_user_program(sed)
add_rust_user_program(xargs)
add_rust_user_program(awk)
add_rust_user_program(nano)
add_rust_user_program(ac)
add_rust_user_program(file)
add_rust_user_program(httpd)
add_rust_user_program(vncd)
add_rust_user_program(rdpd)
add_rust_user_program(vdagent)
if(ANYOS_WEB_VIEW)
  add_rust_user_program(webview)
endif()
add_rust_user_program(vmd)
add_rust_user_program(vmctl)
if(NOT ANYOS_ARCH STREQUAL "arm64")
  add_rust_user_program(avm)
endif()

add_rust_user_program(lxe)
add_rust_user_program(lxelaunch)
add_rust_user_program(lxeopen)
add_rust_user_program(lxegui)
add_rust_user_program(wxe)
add_rust_user_program(wxelaunch)
add_rust_user_program(mxe)
add_rust_user_program(anypkg)
include("${CMAKE_SOURCE_DIR}/cmake/MXE.cmake")
add_rust_user_program(wxeui)
add_rust_user_program(lxed)
add_rust_user_program(ftpd)
add_rust_user_program(testmaild)
add_rust_user_program(zip)
add_rust_user_program(unzip)
add_rust_user_program(gzip)
add_rust_user_program(tar)
add_rust_user_program(apkg)
add_rust_user_program(sh)
if(NOT ANYOS_ARCH STREQUAL "arm64")
  add_rust_user_program(sysupdate)
  add_rust_user_program(avmfetch)
endif()
add_rust_user_program(mode)
add_rust_user_program(bcedit)
add_rust_user_program(sstore)
add_rust_user_program(sget)
add_rust_user_program(sdel)
add_rust_user_program_as(anybench anybench_cmd)
# gunzip is a copy of gzip (detects via argv[0])
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/bin/gunzip
  COMMAND ${CMAKE_COMMAND} -E copy ${SYSROOT_DIR}/System/bin/gzip ${SYSROOT_DIR}/System/bin/gunzip
  DEPENDS ${SYSROOT_DIR}/System/bin/gzip
  COMMENT "Creating gunzip (copy of gzip)"
)
set(RUST_USER_BINS ${RUST_USER_BINS} ${SYSROOT_DIR}/System/bin/gunzip)
add_rust_user_program(banner)
add_rust_user_program(jscript)
add_rust_user_program(node)
add_rust_user_program(npm)
add_rust_user_program(jp2a)
add_rust_user_program(ntp)
add_rust_user_program(ntpd)
add_rust_user_program(neofetch)
add_rust_user_program(nvi)
add_rust_user_program(crust)
add_rust_user_program(ccargo)
add_rust_user_program(git)

add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/bin/cargo
  COMMAND ${CMAKE_COMMAND} -E remove -f ${SYSROOT_DIR}/System/bin/cargo
  COMMAND ${CMAKE_COMMAND} -E create_symlink ccargo ${SYSROOT_DIR}/System/bin/cargo
  DEPENDS ${SYSROOT_DIR}/System/bin/ccargo
  COMMENT "Linking cargo -> ccargo"
)
list(APPEND RUST_USER_BINS ${SYSROOT_DIR}/System/bin/cargo)

add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/bin/rustc
  COMMAND ${CMAKE_COMMAND} -E remove -f ${SYSROOT_DIR}/System/bin/rustc
  COMMAND ${CMAKE_COMMAND} -E create_symlink crust ${SYSROOT_DIR}/System/bin/rustc
  DEPENDS ${SYSROOT_DIR}/System/bin/crust
  COMMENT "Linking rustc -> crust"
)
list(APPEND RUST_USER_BINS ${SYSROOT_DIR}/System/bin/rustc)

add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/bin/anyrc
  COMMAND ${CMAKE_COMMAND} -E remove -f ${SYSROOT_DIR}/System/bin/anyrc
  COMMAND ${CMAKE_COMMAND} -E create_symlink crust ${SYSROOT_DIR}/System/bin/anyrc
  DEPENDS ${SYSROOT_DIR}/System/bin/crust
  COMMENT "Linking anyrc -> crust"
)
list(APPEND RUST_USER_BINS ${SYSROOT_DIR}/System/bin/anyrc)

add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/bin/acargo
  COMMAND ${CMAKE_COMMAND} -E remove -f ${SYSROOT_DIR}/System/bin/acargo
  COMMAND ${CMAKE_COMMAND} -E create_symlink ccargo ${SYSROOT_DIR}/System/bin/acargo
  DEPENDS ${SYSROOT_DIR}/System/bin/ccargo
  COMMENT "Linking acargo -> ccargo"
)
list(APPEND RUST_USER_BINS ${SYSROOT_DIR}/System/bin/acargo)

add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/bin/agit
  COMMAND ${CMAKE_COMMAND} -E remove -f ${SYSROOT_DIR}/System/bin/agit
  COMMAND ${CMAKE_COMMAND} -E create_symlink git ${SYSROOT_DIR}/System/bin/agit
  DEPENDS ${SYSROOT_DIR}/System/bin/git
  COMMENT "Linking agit -> git"
)
list(APPEND RUST_USER_BINS ${SYSROOT_DIR}/System/bin/agit)
# Privileged sbin programs
add_rust_sbin_program(adduser)
add_rust_sbin_program(deluser)
add_rust_sbin_program(addgroup)
add_rust_sbin_program(delgroup)
add_rust_user_program(passwd)
add_rust_sbin_program(fdisk)
add_rust_sbin_program(install)

# true/false: package names are true_cmd/false_cmd (Rust keywords) but binaries named true/false
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/bin/true
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/true_cmd.elf
    ${SYSROOT_DIR}/System/bin/true
  DEPENDS ${WORKSPACE_STAMP} ${ANYELF_EXECUTABLE}
  COMMENT "Converting true ELF to flat binary"
)
list(APPEND RUST_USER_BINS ${SYSROOT_DIR}/System/bin/true)

add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/bin/false
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/false_cmd.elf
    ${SYSROOT_DIR}/System/bin/false
  DEPENDS ${WORKSPACE_STAMP} ${ANYELF_EXECUTABLE}
  COMMENT "Converting false ELF to flat binary"
)
list(APPEND RUST_USER_BINS ${SYSROOT_DIR}/System/bin/false)

# ============================================================
# File system tools (exFAT)
# Shipped under /System/sbin/ — require raw block-device access.
# Package names use underscores because Cargo rejects '.' in names;
# the sysroot binary keeps the canonical dotted name.
# ============================================================
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/sbin/mkfs.exfat
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/mkfs_exfat.elf
    ${SYSROOT_DIR}/System/sbin/mkfs.exfat
  DEPENDS ${WORKSPACE_STAMP} ${ANYELF_EXECUTABLE}
  COMMENT "Converting mkfs.exfat ELF to flat binary"
)
list(APPEND RUST_USER_BINS ${SYSROOT_DIR}/System/sbin/mkfs.exfat)

add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/sbin/fsck.exfat
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/fsck_exfat.elf
    ${SYSROOT_DIR}/System/sbin/fsck.exfat
  DEPENDS ${WORKSPACE_STAMP} ${ANYELF_EXECUTABLE}
  COMMENT "Converting fsck.exfat ELF to flat binary"
)
list(APPEND RUST_USER_BINS ${SYSROOT_DIR}/System/sbin/fsck.exfat)

add_rust_sbin_program(fsck)

# Build folders from before still hold the tools of the removed CoreFS.
file(GLOB _old_tools "${SYSROOT_DIR}/System/sbin/*corefs*")
if(_old_tools)
  file(REMOVE ${_old_tools})
endif()

# ============================================================
# System programs (/System/)
# ============================================================
set(SYSTEM_BINS "")
# Offline NTFS resizing uses a static Linux helper. Cross-host builds may
# opt in with a Linux compiler, sysroot and matching strip tool.
set(NTFS_BRIDGE_DEFAULT OFF)
if(ANYOS_ARCH STREQUAL "x86_64" AND CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux"
    AND CMAKE_HOST_SYSTEM_PROCESSOR MATCHES "^(x86_64|amd64)$")
  set(NTFS_BRIDGE_DEFAULT ON)
endif()
option(ANYOS_NTFS_BRIDGE "Build the offline NTFS resize helper" ${NTFS_BRIDGE_DEFAULT})
if(ANYOS_NTFS_BRIDGE AND ANYOS_ARCH STREQUAL "x86_64")
  set(NTFS_LINUX_CC "gcc" CACHE STRING "Static x86-64 Linux C compiler")
  set(NTFS_LINUX_STRIP "strip" CACHE STRING "Static x86-64 Linux strip tool")
  set(NTFS_SOURCE "${CMAKE_SOURCE_DIR}/third_party/ntfs-3g")
  set(NTFS_HELPER "${SYSROOT_DIR}/System/libexec/ntfsresize-bridge")
  set(NTFS_SOURCE_OUT "${SYSROOT_DIR}/System/share/sources/ntfs-3g")
  set(NTFS_SOURCE_FILES
      "${NTFS_SOURCE}/ntfs-3g_2022.10.3.orig.tar.gz"
      "${NTFS_SOURCE}/ntfs-3g_2022.10.3-1+deb12u3.debian.tar.xz"
      "${NTFS_SOURCE}/COPYING" "${NTFS_SOURCE}/COPYING.LIB"
      "${NTFS_SOURCE}/bridge.c" "${NTFS_SOURCE}/planner.patch"
      "${NTFS_SOURCE}/build-bridge.py")
  set(NTFS_SOURCE_OUTPUTS "")
  foreach(source IN LISTS NTFS_SOURCE_FILES)
    get_filename_component(filename "${source}" NAME)
    list(APPEND NTFS_SOURCE_OUTPUTS "${NTFS_SOURCE_OUT}/${filename}")
  endforeach()
  add_custom_command(
    OUTPUT "${NTFS_HELPER}" ${NTFS_SOURCE_OUTPUTS}
    COMMAND ${CMAKE_COMMAND} -E env "NTFS_LINUX_CC=${NTFS_LINUX_CC}"
            "NTFS_LINUX_STRIP=${NTFS_LINUX_STRIP}"
            python3 "${NTFS_SOURCE}/build-bridge.py" "${NTFS_HELPER}"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${NTFS_SOURCE_OUT}"
    COMMAND ${CMAKE_COMMAND} -E copy ${NTFS_SOURCE_FILES} "${NTFS_SOURCE_OUT}/"
    DEPENDS ${NTFS_SOURCE_FILES} "${SYSROOT_DIR}/.stamp"
    COMMENT "Building offline NTFS resize helper"
    VERBATIM)
  list(APPEND SYSTEM_BINS "${NTFS_HELPER}" ${NTFS_SOURCE_OUTPUTS})
endif()
add_rust_user_program(svc)
add_rust_system_program(init)
add_rust_system_program(audiomon)
add_rust_system_program(storekeeper)
add_rust_system_program(wifimon)
add_rust_system_program(netmon)
add_rust_system_program(btmon)
add_rust_system_program(inputmon)
add_rust_system_program(login)
add_rust_system_program(permdialog)
add_rust_system_program(certdialog)
add_rust_system_program(notifyd)
add_rust_user_program(amid)

# Standalone AVM boots PC guests with SeaBIOS or UEFI in user space.
if(NOT ANYOS_ARCH STREQUAL "arm64")
  set(_AVM_VGA_SOURCE "${CMAKE_SOURCE_DIR}/third_party/seabios/vgabios-stdvga.bin")
  set(_AVM_VGA_SYSROOT "${SYSROOT_DIR}/System/firmware/avm/vgabios-stdvga.bin")
  set(_AVM_VIRTIO_VGA_SOURCE "${CMAKE_SOURCE_DIR}/third_party/seabios/vgabios-virtio.bin")
  set(_AVM_VIRTIO_VGA_SYSROOT "${SYSROOT_DIR}/System/firmware/avm/vgabios-virtio.bin")
  set(_AVM_SEABIOS_SOURCE "${CMAKE_SOURCE_DIR}/third_party/seabios/seabios.bin")
  set(_AVM_SEABIOS_SYSROOT "${SYSROOT_DIR}/System/firmware/avm/seabios.bin")
  add_custom_command(
    OUTPUT ${_AVM_SEABIOS_SYSROOT} ${_AVM_VGA_SYSROOT} ${_AVM_VIRTIO_VGA_SYSROOT}
    COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/firmware/avm
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
      ${_AVM_SEABIOS_SOURCE}
      ${_AVM_SEABIOS_SYSROOT}
    COMMAND ${CMAKE_COMMAND} -E copy_if_different ${_AVM_VGA_SOURCE} ${_AVM_VGA_SYSROOT}
    COMMAND ${CMAKE_COMMAND} -E copy_if_different ${_AVM_VIRTIO_VGA_SOURCE} ${_AVM_VIRTIO_VGA_SYSROOT}
    DEPENDS ${_AVM_SEABIOS_SOURCE} ${_AVM_VGA_SOURCE} ${_AVM_VIRTIO_VGA_SOURCE}
    COMMENT "Installing AVM SeaBIOS firmware to sysroot"
  )
  add_custom_target(avm_seabios_firmware ALL DEPENDS ${_AVM_SEABIOS_SYSROOT} ${_AVM_VGA_SYSROOT} ${_AVM_VIRTIO_VGA_SYSROOT})
  list(APPEND SYSTEM_BINS ${_AVM_SEABIOS_SYSROOT} ${_AVM_VGA_SYSROOT} ${_AVM_VIRTIO_VGA_SYSROOT})
  foreach(_AVM_UEFI_FILE uefi-code.bin uefi-vars.bin uefi-vars-secure.bin)
    set(_AVM_UEFI_SOURCE "${CMAKE_SOURCE_DIR}/third_party/ovmf/${_AVM_UEFI_FILE}")
    set(_AVM_UEFI_SYSROOT "${SYSROOT_DIR}/System/firmware/avm/${_AVM_UEFI_FILE}")
    add_custom_command(
      OUTPUT ${_AVM_UEFI_SYSROOT}
      COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/firmware/avm
      COMMAND ${CMAKE_COMMAND} -E copy_if_different ${_AVM_UEFI_SOURCE} ${_AVM_UEFI_SYSROOT}
      DEPENDS ${_AVM_UEFI_SOURCE}
      COMMENT "Installing ${_AVM_UEFI_FILE} for AVM"
    )
    list(APPEND _AVM_UEFI_FILES ${_AVM_UEFI_SYSROOT})
  endforeach()
  add_custom_target(avm_uefi_firmware ALL DEPENDS ${_AVM_UEFI_FILES})
  list(APPEND SYSTEM_BINS ${_AVM_UEFI_FILES})
endif()
add_rust_user_program(confd)
add_rust_user_program(keyringd)
add_rust_user_program(certd)
add_rust_user_program(spoold)
add_rust_user_program(domain-sync)
add_rust_user_program(contactsd)
add_rust_user_program(contactmcpd)
add_rust_user_program(mailmcpd)
add_rust_user_program(searchd)
add_rust_user_program(dnsd)
add_rust_user_program(networkd)
add_rust_user_program(textmode_console)

# ============================================================
# Desktop GUI applications -> .app bundles in /Applications/
# ============================================================
set(APP_BINS "")
add_app(terminal    ${CMAKE_SOURCE_DIR}/system/utilities/terminal     "Terminal")
add_app(shell       ${CMAKE_SOURCE_DIR}/system/utilities/shell        "Shell")
add_app_in_folder(taskmanager ${CMAKE_SOURCE_DIR}/system/utilities/taskmanager  "Activity Monitor" "Management")
add_app(settings    ${CMAKE_SOURCE_DIR}/system/compositor/settings     "Settings")
add_app(finder      ${CMAKE_SOURCE_DIR}/system/compositor/finder       "Finder")
add_app(diskutil   ${CMAKE_SOURCE_DIR}/system/utilities/diskutil     "Disk Utility")
add_app(eventviewer ${CMAKE_SOURCE_DIR}/system/utilities/eventviewer  "Event Viewer")
add_app(anybout    ${CMAKE_SOURCE_DIR}/system/compositor/anybout     "About anyOS")
add_app(anytrace    ${CMAKE_SOURCE_DIR}/system/utilities/anytrace     "anyTrace")
add_app(notepad     ${CMAKE_SOURCE_DIR}/apps/notepad        "Notepad")
add_app(anypage     ${CMAKE_SOURCE_DIR}/apps/anypage        "anyPage")
# Older builds of this folder have them, anyPage took their place.
file(REMOVE_RECURSE "${SYSROOT_DIR}/Applications/Texts.app" "${SYSROOT_DIR}/Applications/PDF Editor.app")
add_app(imgview     ${CMAKE_SOURCE_DIR}/apps/imgview        "Image Viewer")
add_app(videoplayer ${CMAKE_SOURCE_DIR}/apps/videoplayer    "Video Player")
add_app_in_folder(diagnostics ${CMAKE_SOURCE_DIR}/apps/diagnostics    "Diagnostics" "Management")
add_app(devicemanager        ${CMAKE_SOURCE_DIR}/apps/devicemanager  "Device Manager")
if(ANYOS_DRIVER_ASSISTANCE)
  add_app(driverassist ${CMAKE_SOURCE_DIR}/apps/driverassist "Remote Driver Assistance")
endif()
add_app(calc        ${CMAKE_SOURCE_DIR}/apps/calc           "Calculator")
add_app(anycal      ${CMAKE_SOURCE_DIR}/apps/anycal         "anyCal")
add_app(fontviewer  ${CMAKE_SOURCE_DIR}/apps/fontviewer     "Font Viewer")
add_app(clock       ${CMAKE_SOURCE_DIR}/apps/clock          "Clock")
add_app(screenshot  ${CMAKE_SOURCE_DIR}/apps/screenshot     "Screenshot")
# surf TLS now pure Rust (libtls) — skip on ARM64 only because libhttp .so is x86_64
if(NOT ANYOS_ARCH STREQUAL "arm64")
  add_app(surf        ${CMAKE_SOURCE_DIR}/apps/surf           "Surf")
endif()
add_app(demo_anyui  ${CMAKE_SOURCE_DIR}/apps/demo_anyui     "anyUI Demo")
add_app(anycode     ${CMAKE_SOURCE_DIR}/apps/anycode        "anyOS Studio")
add_app(paint       ${CMAKE_SOURCE_DIR}/apps/paint          "Paint")
add_app(minesweeper ${CMAKE_SOURCE_DIR}/apps/minesweeper   "Minesweeper")
add_app(solitaire   ${CMAKE_SOURCE_DIR}/apps/solitaire     "Solitaire")
add_app(sudoku      ${CMAKE_SOURCE_DIR}/apps/sudoku        "Sudoku")
add_app(webmanager  ${CMAKE_SOURCE_DIR}/apps/webmanager    "Web Manager")
add_app(diff        ${CMAKE_SOURCE_DIR}/apps/diff           "Diff")
add_app(mdview      ${CMAKE_SOURCE_DIR}/apps/mdview         "Markdown Viewer")
add_app(clipman     ${CMAKE_SOURCE_DIR}/apps/clipman        "Clipboard Manager")
add_app(calendar    ${CMAKE_SOURCE_DIR}/apps/calendar       "Calendar")
add_app(vnc-settings ${CMAKE_SOURCE_DIR}/apps/vnc-settings "VNC Settings")
add_app(ftp-settings ${CMAKE_SOURCE_DIR}/apps/ftp-settings "FTP Settings")
add_app(mousetest   ${CMAKE_SOURCE_DIR}/apps/mousetest     "Mouse Test")
add_app(anybench    ${CMAKE_SOURCE_DIR}/apps/anybench      "anyBench")
add_app(gldemo      ${CMAKE_SOURCE_DIR}/apps/gldemo        "GL Demo")
set(forger_RESOURCES "${FORGER_TEXTURES_DIR}")
set(forger_RESOURCE_DEPS ${FORGER_TEXTURES})
add_app(forger      ${CMAKE_SOURCE_DIR}/apps/forger        "Forger")
add_app(iconview    ${CMAKE_SOURCE_DIR}/apps/iconview      "Icon Browser")
add_app(store       ${CMAKE_SOURCE_DIR}/apps/store         "App Store")
# Data files are independently replaceable and included in offline images.
set(STORE_DATA_DIR "${SYSROOT_DIR}/System/share/store")
foreach(_catalog IN ITEMS catalog.tsv debian.tsv android.tsv android-icons.tsv details-linux.tsv details-android.tsv)
  add_custom_command(
    OUTPUT "${STORE_DATA_DIR}/${_catalog}"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${STORE_DATA_DIR}"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
      "${CMAKE_SOURCE_DIR}/apps/store/${_catalog}" "${STORE_DATA_DIR}/${_catalog}"
    DEPENDS "${CMAKE_SOURCE_DIR}/apps/store/${_catalog}"
    VERBATIM
  )
  list(APPEND SYSTEM_BINS "${STORE_DATA_DIR}/${_catalog}")
endforeach()
add_custom_target(store-data DEPENDS "${STORE_DATA_DIR}/catalog.tsv" "${STORE_DATA_DIR}/debian.tsv"
  "${STORE_DATA_DIR}/android.tsv" "${STORE_DATA_DIR}/android-icons.tsv"
  "${STORE_DATA_DIR}/details-linux.tsv" "${STORE_DATA_DIR}/details-android.tsv")

add_app(contacts    ${CMAKE_SOURCE_DIR}/apps/contacts      "Contacts")
if(NOT ANYOS_ARCH STREQUAL "arm64")
  add_app(avmmanager  ${CMAKE_SOURCE_DIR}/apps/avmmanager   "AVM")


endif()
add_app(anymail     ${CMAKE_SOURCE_DIR}/apps/anymail       "anyMail")
add_app(anyzilla    ${CMAKE_SOURCE_DIR}/apps/anyzilla      "anyzilla")
add_app(rdpclient  ${CMAKE_SOURCE_DIR}/apps/rdpclient    "Remote Desktop")
add_app_in_folder(amiconsole  ${CMAKE_SOURCE_DIR}/system/utilities/amiconsole  "AMI Console" "Management")
add_app_in_folder(backuprestore ${CMAKE_SOURCE_DIR}/system/utilities/backuprestore "Backup & Restore" "Management")
add_app_in_folder(configexplorer ${CMAKE_SOURCE_DIR}/system/utilities/configexplorer "Config Explorer" "Management")
add_app_in_folder(servicemanager ${CMAKE_SOURCE_DIR}/system/utilities/servicemanager "Service Manager" "Management")
add_app_in_folder(lxemanager ${CMAKE_SOURCE_DIR}/apps/lxemanager "LXE Manager" "Management")
if(NOT ANYOS_ARCH STREQUAL "arm64")
  add_app_in_folder(lxeshell ${CMAKE_SOURCE_DIR}/apps/lxeshell "LXE Shell" "Management")
endif()
add_app(assistant ${CMAKE_SOURCE_DIR}/apps/assistant "Assistant")
add_app(notifications ${CMAKE_SOURCE_DIR}/apps/notifications "Notifications")
# Only installation media carry the installer. It is no application of the
# installed system, so it stays out of the sysroot, disk images and updates.
set(INSTALLER_BUNDLE "${CMAKE_BINARY_DIR}/media/Installer.app")
add_app_bundle(installer ${CMAKE_SOURCE_DIR}/apps/installer "Installer" "${INSTALLER_BUNDLE}")
# Offered as a package (docs/packages.md), not part of the system
add_app_bundle(installprep ${CMAKE_SOURCE_DIR}/apps/installprep "Install-Preparation" "${CMAKE_BINARY_DIR}/packages/Install-Preparation.app")
add_app(keyboard     ${CMAKE_SOURCE_DIR}/apps/keyboard      "Keyboard")
add_app(updater      ${CMAKE_SOURCE_DIR}/apps/updater       "Software Update")
add_app(diskusage    ${CMAKE_SOURCE_DIR}/apps/diskusage     "Disk Usage")
add_app(anysonar     ${CMAKE_SOURCE_DIR}/apps/anysonar      "anysonar")
add_app(anysky       ${CMAKE_SOURCE_DIR}/apps/anysky        "anySky")
add_system_app(accounts     ${CMAKE_SOURCE_DIR}/apps/accounts              "Accounts")
add_system_app(runner       ${CMAKE_SOURCE_DIR}/system/utilities/runner     "Runner")

# ============================================================
# Session host, Desktop shell, Crash dialog
# ============================================================

# displayd — Multi-monitor layout daemon (standalone workspace, kernel target)
set(DISPLAYD_SRC_DIR ${CMAKE_SOURCE_DIR}/system/daemons/displayd)
set(DISPLAYD_ELF "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/displayd.elf")
add_custom_command(
  OUTPUT ${DISPLAYD_ELF}
  COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
    ${CARGO_EXECUTABLE} build --release --quiet
    --manifest-path ${DISPLAYD_SRC_DIR}/Cargo.toml
    --target ${KERNEL_TARGET_JSON}
    --target-dir ${CMAKE_BINARY_DIR}/kernel
    ${ANYOS_BUILD_STD_ARGS}
  DEPENDS
    ${DISPLAYD_SRC_DIR}/Cargo.toml
    ${DISPLAYD_SRC_DIR}/build.rs
    ${DISPLAYD_SRC_DIR}/src/main.rs
    ${DISPLAYD_SRC_DIR}/src/protocol.rs
    ${DISPLAYD_SRC_DIR}/src/schema.rs
    ${STDLIB_DEPS}
  DEPFILE "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/displayd.d"
  WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
  COMMENT "Building system program: displayd"
)
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/displayd
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${DISPLAYD_ELF}
    ${SYSROOT_DIR}/System/displayd
  DEPENDS ${DISPLAYD_ELF} ${ANYELF_EXECUTABLE}
  COMMENT "Converting displayd ELF to flat binary"
)
list(APPEND SYSTEM_BINS ${SYSROOT_DIR}/System/displayd)

# fontd — Font server daemon (standalone workspace, kernel target)
set(FONTD_SRC_DIR ${CMAKE_SOURCE_DIR}/system/daemons/fontd)
set(FONTD_ELF "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/fontd.elf")
add_custom_command(
  OUTPUT ${FONTD_ELF}
  COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
    ${CARGO_EXECUTABLE} build --release --quiet
    --manifest-path ${FONTD_SRC_DIR}/Cargo.toml
    --target ${KERNEL_TARGET_JSON}
    --target-dir ${CMAKE_BINARY_DIR}/kernel
    ${ANYOS_BUILD_STD_ARGS}
  DEPENDS
    ${FONTD_SRC_DIR}/Cargo.toml
    ${FONTD_SRC_DIR}/build.rs
    ${FONTD_SRC_DIR}/src/main.rs
    ${FONTD_SRC_DIR}/src/cache.rs
    ${FONTD_SRC_DIR}/src/loader.rs
    ${FONTD_SRC_DIR}/src/protocol.rs
    ${STDLIB_DEPS}
  DEPFILE "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/fontd.d"
  WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
  COMMENT "Building system program: fontd"
)
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/fontd
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${FONTD_ELF}
    ${SYSROOT_DIR}/System/fontd
  DEPENDS ${FONTD_ELF} ${ANYELF_EXECUTABLE}
  COMMENT "Converting fontd ELF to flat binary"
)
list(APPEND SYSTEM_BINS ${SYSROOT_DIR}/System/fontd)

# Sessionhost (standalone workspace, kernel target)
set(SESSIONHOST_SRC_DIR ${CMAKE_SOURCE_DIR}/system/compositor/sessionhost)
set(SESSIONHOST_ELF "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/sessionhost.elf")
file(GLOB SESSIONHOST_RS CONFIGURE_DEPENDS "${SESSIONHOST_SRC_DIR}/src/*.rs")
add_custom_command(
  OUTPUT ${SESSIONHOST_ELF}
  COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
    ${CARGO_EXECUTABLE} build --release --quiet
    --manifest-path ${SESSIONHOST_SRC_DIR}/Cargo.toml
    --target ${KERNEL_TARGET_JSON}
    --target-dir ${CMAKE_BINARY_DIR}/kernel
    ${ANYOS_BUILD_STD_ARGS}
  DEPENDS
    ${SESSIONHOST_SRC_DIR}/Cargo.toml
    ${SESSIONHOST_SRC_DIR}/build.rs
    ${SESSIONHOST_RS}
    ${STDLIB_DEPS}
  DEPFILE "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/sessionhost.d"
  WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
  COMMENT "Building system program: sessionhost"
)
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/Sessionhost
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${SESSIONHOST_ELF}
    ${SYSROOT_DIR}/System/Sessionhost
  DEPENDS ${SESSIONHOST_ELF} ${ANYELF_EXECUTABLE}
  COMMENT "Converting sessionhost ELF to flat binary"
)
list(APPEND SYSTEM_BINS ${SYSROOT_DIR}/System/Sessionhost)

# Desktop shell (standalone workspace, kernel target)
set(DESKTOPD_SRC_DIR ${CMAKE_SOURCE_DIR}/system/daemons/desktopd)
file(GLOB_RECURSE DESKTOPD_SOURCES CONFIGURE_DEPENDS
  ${DESKTOPD_SRC_DIR}/src/*.rs
  ${CMAKE_SOURCE_DIR}/libs/libanyui_client/src/*.rs
  ${CMAKE_SOURCE_DIR}/libs/libconf_schema/src/*.rs
)
set(DESKTOPD_ELF "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/desktopd.elf")
add_custom_command(
  OUTPUT ${DESKTOPD_ELF}
  COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
    ${CARGO_EXECUTABLE} build --release --quiet
    --manifest-path ${DESKTOPD_SRC_DIR}/Cargo.toml
    --target ${KERNEL_TARGET_JSON}
    --target-dir ${CMAKE_BINARY_DIR}/kernel
    ${ANYOS_BUILD_STD_ARGS}
  DEPENDS
    ${DESKTOPD_SRC_DIR}/Cargo.toml
    ${DESKTOPD_SRC_DIR}/build.rs
    ${DESKTOPD_SOURCES}
    ${STDLIB_DEPS}
  DEPFILE "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/desktopd.d"
  WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
  COMMENT "Building system program: desktopd"
)
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/Desktop
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${DESKTOPD_ELF}
    ${SYSROOT_DIR}/System/Desktop
  DEPENDS ${DESKTOPD_ELF} ${ANYELF_EXECUTABLE}
  COMMENT "Converting desktopd ELF to flat binary"
)
list(APPEND SYSTEM_BINS ${SYSROOT_DIR}/System/Desktop)

# CrashDialog (standalone workspace, kernel target, .app bundle)
set(CRASHDIALOG_SRC_DIR ${CMAKE_SOURCE_DIR}/system/compositor/crashdialog)
set(CRASHDIALOG_ELF "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/crashdialog.elf")
add_custom_command(
  OUTPUT ${CRASHDIALOG_ELF}
  COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
    ${CARGO_EXECUTABLE} build --release --quiet
    --manifest-path ${CRASHDIALOG_SRC_DIR}/Cargo.toml
    --target ${KERNEL_TARGET_JSON}
    --target-dir ${CMAKE_BINARY_DIR}/kernel
    ${ANYOS_BUILD_STD_ARGS}
  DEPENDS
    ${CRASHDIALOG_SRC_DIR}/Cargo.toml
    ${CRASHDIALOG_SRC_DIR}/build.rs
    ${CRASHDIALOG_SRC_DIR}/src/main.rs
    ${STDLIB_DEPS}
  DEPFILE "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/crashdialog.d"
  WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
  COMMENT "Building system program: crashdialog"
)
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/CrashDialog.app/CrashDialog
  COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/CrashDialog.app
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    ${CRASHDIALOG_SRC_DIR}/Info.conf
    ${SYSROOT_DIR}/System/CrashDialog.app/Info.conf
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${CRASHDIALOG_ELF}
    ${SYSROOT_DIR}/System/CrashDialog.app/CrashDialog
  DEPENDS ${CRASHDIALOG_ELF} ${ANYELF_EXECUTABLE} ${CRASHDIALOG_SRC_DIR}/Info.conf
  COMMENT "Converting crashdialog ELF to flat binary"
)
list(APPEND SYSTEM_BINS ${SYSROOT_DIR}/System/CrashDialog.app/CrashDialog)

# ============================================================
# Compositor and Dock
# ============================================================
# Compositor (special output path: /System/compositor/compositor)
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/compositor/compositor
  COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/compositor
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${USER_TARGET_DIR}/${USER_TARGET_TRIPLE}/release/compositor.elf
    ${SYSROOT_DIR}/System/compositor/compositor
  DEPENDS ${WORKSPACE_STAMP} ${ANYELF_EXECUTABLE}
  COMMENT "Converting compositor ELF to flat binary"
)
list(APPEND SYSTEM_BINS ${SYSROOT_DIR}/System/compositor/compositor)

# Dock (uses kernel target, built separately)
set(DOCK_SRC_DIR ${CMAKE_SOURCE_DIR}/system/compositor/dock)
# The compositor and the Dock exchange data in formats from libdesktop.
file(GLOB_RECURSE DOCK_RS CONFIGURE_DEPENDS
  "${DOCK_SRC_DIR}/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libdesktop/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libpixel/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libanyui_client/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/libconf_schema/src/*.rs"
  "${CMAKE_SOURCE_DIR}/libs/librender/src/*.rs"
)
set(DOCK_ELF "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/dock.elf")
add_custom_command(
  OUTPUT ${DOCK_ELF}
  COMMAND ${CMAKE_COMMAND} -E env "RUSTFLAGS=-Awarnings"
    ${CARGO_EXECUTABLE} build --release --quiet
    --manifest-path ${DOCK_SRC_DIR}/Cargo.toml
    --target ${KERNEL_TARGET_JSON}
    --target-dir ${CMAKE_BINARY_DIR}/kernel
    ${ANYOS_BUILD_STD_ARGS}
  DEPENDS
    ${DOCK_SRC_DIR}/Cargo.toml
    ${DOCK_SRC_DIR}/build.rs
    ${DOCK_RS}
    ${STDLIB_DEPS}
  DEPFILE "${CMAKE_BINARY_DIR}/kernel/${KERNEL_TARGET_TRIPLE}/release/dock.d"
  WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
  COMMENT "Building system program: dock"
)
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/System/compositor/dock
  COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/compositor
  COMMAND ${ANYELF_EXECUTABLE} bin
    ${DOCK_ELF}
    ${SYSROOT_DIR}/System/compositor/dock
  DEPENDS ${DOCK_ELF} ${ANYELF_EXECUTABLE}
  COMMENT "Converting dock ELF to flat binary"
)
list(APPEND SYSTEM_BINS ${SYSROOT_DIR}/System/compositor/dock)

# ============================================================
# Sysroot overlay and user provisioning
# ============================================================
# Copy any extra sysroot files from tools/sysroot
# A directory as dependency does not notice a changed file inside.
file(GLOB_RECURSE SYSROOT_FILES CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/sysroot/*")
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/.stamp
  COMMAND ${CMAKE_COMMAND} -E copy_directory
    ${CMAKE_SOURCE_DIR}/sysroot
    ${SYSROOT_DIR}
  COMMAND python3 "${CMAKE_SOURCE_DIR}/scripts/build_translations.py"
    "${CMAKE_SOURCE_DIR}/sysroot/System/translations" "${SYSROOT_DIR}/System/translations"
  # An incremental overlay copy does not remove previously shipped files.
  COMMAND ${CMAKE_COMMAND} -E rm -rf
    "${SYSROOT_DIR}/Applications/ASL Manager.app"
    "${SYSROOT_DIR}/Applications/ASL Console.app"
    "${SYSROOT_DIR}/Applications/Installer.app"
    "${SYSROOT_DIR}/Applications/VM Manager.app"
    "${SYSROOT_DIR}/Applications/anyOS Code.app"
    ${SYSROOT_DIR}/System/fonts/sfpro.ttf
    ${SYSROOT_DIR}/System/fonts/sfpro-bold.ttf
    ${SYSROOT_DIR}/System/fonts/sfpro-thin.ttf
    ${SYSROOT_DIR}/System/fonts/sfpro-italic.ttf
    ${SYSROOT_DIR}/System/fonts/andale-mono.ttf
    ${SYSROOT_DIR}/System/etc/asl/toolchains
    ${SYSROOT_DIR}/System/etc/svc/asld
    ${SYSROOT_DIR}/System/bin/asld
    ${SYSROOT_DIR}/System/bin/aslctl
    ${SYSROOT_DIR}/System/bin/aslconsoled
    ${SYSROOT_DIR}/System/bin/aslfsd
    ${SYSROOT_DIR}/System/bin/aslnetd
    ${SYSROOT_DIR}/System/bin/aslobsd
    ${SYSROOT_DIR}/System/var/asl/firmware/seabios.bin
    ${SYSROOT_DIR}/System/var/asl/firmware/vgabios-stdvga.bin
  COMMAND ${CMAKE_COMMAND} -E touch ${SYSROOT_DIR}/.stamp
  DEPENDS ${SYSROOT_FILES} "${CMAKE_SOURCE_DIR}/scripts/build_translations.py"
  COMMENT "Populating sysroot from tools/sysroot"
)

# One lazy fallback face shared by all clients of libfont.
option(ANYOS_CJK_FONT "Include Droid Sans Fallback for East Asian text" ON)
set(ANYOS_CJK_FONT_FILE "" CACHE FILEPATH "Existing AOSP DroidSansFallbackFull.ttf")
set(_cjk_font "${SYSROOT_DIR}/System/fonts/DroidSansFallbackFull.ttf")
if(ANYOS_CJK_FONT)
  add_custom_command(
    OUTPUT "${_cjk_font}"
    COMMAND "${CMAKE_COMMAND}" "-DINPUT=${ANYOS_CJK_FONT_FILE}" "-DOUTPUT=${_cjk_font}"
            -P "${CMAKE_SOURCE_DIR}/cmake/StageCjkFont.cmake"
    DEPENDS "${CMAKE_SOURCE_DIR}/cmake/StageCjkFont.cmake" ${ANYOS_CJK_FONT_FILE}
    COMMENT "Verifying and staging Droid Sans Fallback"
    VERBATIM)
  list(APPEND RUST_USER_BINS "${_cjk_font}")
else()
  file(REMOVE "${_cjk_font}")
endif()

# Copy bootloader binaries to sysroot so the installer can find them
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/boot/stage1.bin ${SYSROOT_DIR}/boot/stage2.bin
  COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/boot
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    ${CMAKE_BINARY_DIR}/stage1.bin ${SYSROOT_DIR}/boot/stage1.bin
  COMMAND ${CMAKE_COMMAND} -E copy_if_different
    ${CMAKE_BINARY_DIR}/stage2.bin ${SYSROOT_DIR}/boot/stage2.bin
  DEPENDS ${CMAKE_BINARY_DIR}/stage1.bin ${CMAKE_BINARY_DIR}/stage2.bin
  COMMENT "Installing bootloader binaries to sysroot"
)
add_custom_target(bootloader_sysroot DEPENDS
  ${SYSROOT_DIR}/boot/stage1.bin
  ${SYSROOT_DIR}/boot/stage2.bin
)

if(ANYOS_ARCH STREQUAL "arm64")
  # sshd was already removed from the svc schema source tree (32-bit C
  # daemon, gone in the 32-bit cleanup); only httpd assets need stripping
  # for ARM64 here.
  file(REMOVE "${SYSROOT_DIR}/System/etc/httpd/httpd.conf")
  file(REMOVE "${SYSROOT_DIR}/System/etc/httpd/sites/default")
endif()
# ── Hardware firmware blobs (WiFi, Bluetooth) ──────────────────────────────
set(RTL8852B_FIRMWARE "${SYSROOT_DIR}/System/Drivers/wifi/rtw8852b_fw-1.bin")
set(NETWORK_FIRMWARE "${RTL8852B_FIRMWARE}")
set(_wifi_manifest "${CMAKE_SOURCE_DIR}/drivers/network/wifi.sha256")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_wifi_manifest}")
file(STRINGS "${_wifi_manifest}" _wifi_entries)
set(_wifi_sources "")
foreach(_entry IN LISTS _wifi_entries)
  string(REGEX REPLACE "^[a-f0-9]+ +" "" _name "${_entry}")
  list(APPEND _wifi_sources "${CMAKE_SOURCE_DIR}/sysroot/System/Drivers/wifi/${_name}")
  list(APPEND NETWORK_FIRMWARE "${SYSROOT_DIR}/System/Drivers/wifi/${_name}")
endforeach()
set(_wifi_downloads
  "${CMAKE_SOURCE_DIR}/drivers/network/iwl_wifi/pnvm.sha256"
  "${CMAKE_SOURCE_DIR}/drivers/network/iwl_wifi/ucode.sha256"
  "${CMAKE_SOURCE_DIR}/drivers/network/wlan/firmware.sha256"
  "${CMAKE_SOURCE_DIR}/drivers/network/wlan/rtw88.sha256")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${_wifi_downloads})
foreach(_manifest IN LISTS _wifi_downloads)
  file(STRINGS "${_manifest}" _entries)
  foreach(_entry IN LISTS _entries)
    string(REGEX REPLACE "^[a-f0-9]+ +" "" _name "${_entry}")
    list(APPEND NETWORK_FIRMWARE "${SYSROOT_DIR}/System/Drivers/wifi/${_name}")
  endforeach()
endforeach()
set(_wired_downloads "${CMAKE_SOURCE_DIR}/drivers/network/realtek/firmware.sha256")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_wired_downloads}")
file(STRINGS "${_wired_downloads}" _entries)
foreach(_entry IN LISTS _entries)
  string(REGEX REPLACE "^[a-f0-9]+ +" "" _name "${_entry}")
  list(APPEND NETWORK_FIRMWARE "${SYSROOT_DIR}/System/Drivers/ethernet/${_name}")
endforeach()
add_custom_command(
  OUTPUT ${NETWORK_FIRMWARE}
  COMMAND ${PYTHON_EXECUTABLE}
    "${CMAKE_SOURCE_DIR}/scripts/stage-rtl8852b-firmware.py"
    --output "${RTL8852B_FIRMWARE}"
  DEPENDS
    "${SYSROOT_DIR}/.stamp"
    "${CMAKE_SOURCE_DIR}/scripts/stage-rtl8852b-firmware.py"
    "${CMAKE_SOURCE_DIR}/kernel/src/drivers/network/rtw89/firmware.sha256"
    "${_wifi_manifest}" ${_wifi_downloads} ${_wired_downloads} ${_wifi_sources}
  COMMENT "Staging verified network firmware and licenses"
)
include("${CMAKE_SOURCE_DIR}/cmake/AmdGraphics.cmake")
# Driver modules built before, with their licence texts beside them. Nothing
# loads them unless the start menu or modules.conf asks for it.
set(ANYOS_DRIVER_MODULES "" CACHE STRING "Files from scripts/build_drm_module.py for the image, such as i915.mod")
foreach(_module IN LISTS ANYOS_DRIVER_MODULES)
  string(REGEX REPLACE "\\.mod$" ".licences.txt" _texts "${_module}")
  foreach(_file IN ITEMS "${_module}" "${_texts}")
    get_filename_component(_name "${_file}" NAME)
    set(_target "${SYSROOT_DIR}/System/Drivers/modules/${_name}")
    add_custom_command(
      OUTPUT "${_target}"
      COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/System/Drivers/modules"
      COMMAND ${CMAKE_COMMAND} -E copy "${_file}" "${_target}"
      DEPENDS "${SYSROOT_DIR}/.stamp" "${_file}")
    list(APPEND NETWORK_FIRMWARE "${_target}")
  endforeach()
endforeach()
# Intel's firmware for the power saving of i915.mod
set(_i915_firmware "${CMAKE_SOURCE_DIR}/scripts/stage_i915_firmware.py")
if(ANYOS_DRIVER_MODULES MATCHES "(^|[/;])i915\\.mod(;|$)")
  add_custom_command(
    OUTPUT "${CMAKE_BINARY_DIR}/i915-firmware.stamp"
    COMMAND ${PYTHON_EXECUTABLE} "${_i915_firmware}" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/i915-firmware.stamp"
    DEPENDS "${SYSROOT_DIR}/.stamp" "${_i915_firmware}" "${CMAKE_SOURCE_DIR}/drivers/gpu/intel/linux/firmware.sha256"
    COMMENT "Staging Intel's graphics firmware")
  list(APPEND NETWORK_FIRMWARE "${CMAKE_BINARY_DIR}/i915-firmware.stamp")
else()
  execute_process(COMMAND ${PYTHON_EXECUTABLE} "${_i915_firmware}" --remove "${SYSROOT_DIR}"
    "${CMAKE_BINARY_DIR}/i915-firmware.stamp")
endif()
if(EXISTS "${CMAKE_SOURCE_DIR}/sysroot/System/Drivers/README")
  file(COPY "${CMAKE_SOURCE_DIR}/sysroot/System/Drivers/README"
       DESTINATION "${SYSROOT_DIR}/System/Drivers")
endif()

# Windows drivers whose license allows redistribution. The kernel starts them
# by their INF file when a device has no driver of its own.
if(NOT ANYOS_ARCH STREQUAL "arm64")
  set(_nt "${CMAKE_SOURCE_DIR}/third_party/virtio-win")
  file(GLOB _nt_files CONFIGURE_DEPENDS "${_nt}/*/*.inf" "${_nt}/*/*.cat" "${_nt}/*/*.sys")
  foreach(_file IN LISTS _nt_files "${_nt}/LICENSE")
    file(RELATIVE_PATH _name "${_nt}" "${_file}")
    if(_name STREQUAL "LICENSE")
      set(_name "LICENSE.virtio-win.txt")
    endif()
    set(_target "${SYSROOT_DIR}/System/Drivers/nt/${_name}")
    add_custom_command(OUTPUT "${_target}"
      COMMAND ${CMAKE_COMMAND} -E copy "${_file}" "${_target}"
      DEPENDS "${_file}" "${SYSROOT_DIR}/.stamp")
    list(APPEND NETWORK_FIRMWARE "${_target}")
  endforeach()
endif()

# WiFi credential storage directory
file(MAKE_DIRECTORY "${SYSROOT_DIR}/System/etc/wifi")

# FTP public share directory with a test file for download verification.
file(MAKE_DIRECTORY "${SYSROOT_DIR}/Users/Shared/ftp")
if(NOT EXISTS "${SYSROOT_DIR}/Users/Shared/ftp/README.txt")
  file(COPY "${CMAKE_SOURCE_DIR}/defaults/Users/shared/ftp/README.txt"
       DESTINATION "${SYSROOT_DIR}/Users/Shared/ftp")
endif()

# User provisioning from config/users.conf
set(PROVISION_DEPS "")
set(ANYOS_USERS_CONF "${CMAKE_SOURCE_DIR}/config/users.conf" CACHE FILEPATH "User provisioning file")
if(EXISTS "${ANYOS_USERS_CONF}")
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/System/users/.provisioned
    COMMAND ${CMAKE_COMMAND}
      -DUSERS_CONF=${ANYOS_USERS_CONF}
      -DCONFIG_DIR=${CMAKE_SOURCE_DIR}/config
      -DSYSROOT_DIR=${SYSROOT_DIR}
      -P ${CMAKE_SOURCE_DIR}/config/provision_users.cmake
    COMMAND ${CMAKE_COMMAND} -E touch ${SYSROOT_DIR}/System/users/.provisioned
    DEPENDS
      ${ANYOS_USERS_CONF}
      ${CMAKE_SOURCE_DIR}/config/provision_users.cmake
      ${SYSROOT_DIR}/.stamp
    COMMENT "Provisioning Users from config/users.conf"
  )
  set(PROVISION_DEPS ${SYSROOT_DIR}/System/users/.provisioned)
endif()

# Network configuration of the image, written by build.sh and run.sh (--ip).
# It has its own rule because the overlay copy above restores the default file.
set(NETWORK_CONFIG "${CMAKE_BINARY_DIR}/network-interfaces")
if(NOT EXISTS "${NETWORK_CONFIG}")
  configure_file("${CMAKE_SOURCE_DIR}/sysroot/System/etc/network/interfaces" "${NETWORK_CONFIG}" COPYONLY)
endif()
set(NETWORK_CONFIG_SYSROOT "${SYSROOT_DIR}/System/etc/network/interfaces")
add_custom_command(
  OUTPUT ${NETWORK_CONFIG_SYSROOT}
  COMMAND ${CMAKE_COMMAND} -E copy ${NETWORK_CONFIG} ${NETWORK_CONFIG_SYSROOT}
  COMMAND ${CMAKE_COMMAND} -E touch ${NETWORK_CONFIG_SYSROOT}
  DEPENDS ${NETWORK_CONFIG} ${SYSROOT_DIR}/.stamp
  COMMENT "Installing the network configuration"
)
list(APPEND PROVISION_DEPS ${NETWORK_CONFIG_SYSROOT})

# CrashDialog is installed directly instead of using mkappbundle.
record_mcp_bundle(crashdialog "${CRASHDIALOG_SRC_DIR}" "${SYSROOT_DIR}/System/CrashDialog.app")
get_property(_mcp_bundles GLOBAL PROPERTY ANYOS_MCP_BUNDLES)
file(GENERATE OUTPUT "${CMAKE_BINARY_DIR}/mcp-bundles.tsv" CONTENT "${_mcp_bundles}")
