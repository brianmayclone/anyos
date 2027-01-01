# ============================================================
# 64-bit C/C++ Toolchain (clang + libc64 + libcxx)
# ============================================================
# The 32-bit C world (libc, TCC, NASM, make, dash, ssh/sshd/scp, curl,
# libgit2, ClassiCube) was removed in the 32-bit cleanup. /System/bin no
# longer ships any i686-elf-built programs.

# ARM64 port: C toolchain is x86-only for now — skip entirely
if(ANYOS_ARCH STREQUAL "arm64")
  set(C_TOOLCHAIN_DEPS "")
  set(CXX_TOOLCHAIN_DEPS "")
  return()
endif()

# ============================================================
# 64-bit C Library (libc64 — uses clang, no cross-compiler needed)
# ============================================================
find_program(CLANG_EXECUTABLE NAMES clang
  HINTS /usr/bin /usr/local/bin
        "$ENV{HOME}/opt/cross/bin"
        "C:/msys64/mingw64/bin"
        "C:/msys64/clang64/bin"
)
if(NOT CLANG_EXECUTABLE)
  message(FATAL_ERROR "clang not found. Install clang (e.g. pacman -S mingw-w64-x86_64-clang on MSYS2).")
endif()
find_program(CLANGXX_EXECUTABLE NAMES clang++
  HINTS /usr/bin /usr/local/bin
        "$ENV{HOME}/opt/cross/bin"
        "C:/msys64/mingw64/bin"
        "C:/msys64/clang64/bin"
)
get_filename_component(CLANG_BIN_DIR "${CLANG_EXECUTABLE}" DIRECTORY)
find_program(LLVM_AR_EXECUTABLE NAMES llvm-ar ar HINTS "${CLANG_BIN_DIR}")
message(STATUS "Found clang: ${CLANG_EXECUTABLE}")
message(STATUS "Found clang++: ${CLANGXX_EXECUTABLE}")
message(STATUS "Found ar (for 64-bit): ${LLVM_AR_EXECUTABLE}")

# On Windows, clang and MSYS2 utilities (rm, mkdir) may not be in PATH when
# invoked from cmd.exe.  Prepend both the clang bin dir and the MSYS2 usr/bin.
if(WIN32)
  get_filename_component(MSYS_USR_BIN_DIR "${MAKE_EXECUTABLE}" DIRECTORY)
  set(CLANG_WRAPPER "${CMAKE_BINARY_DIR}/clang_env.cmd")
  file(WRITE "${CLANG_WRAPPER}" "@set \"PATH=${CLANG_BIN_DIR};${MSYS_USR_BIN_DIR};%PATH%\"\n@%*\n")
  set(CLANG_ENV "${CLANG_WRAPPER}")
else()
  set(CLANG_ENV "")
endif()

# LXE's user launcher is a Linux ELF. It runs before the requested program
# and must not depend on either the native libc or a guest package.
set(LXE_USER_DIR "${SYSROOT_DIR}/System/var/lxe/rootfs/usr/local/bin")
set(LXE_USER_ELF "${LXE_USER_DIR}/lxe-user")
# mkimage recognizes LXE executables by exact POSIX mode 0755. Linkers
# inherit the builder's umask, so always stage helper binaries explicitly.
if(CMAKE_HOST_UNIX)
  set(LXE_USER_PERMISSIONS COMMAND chmod 0755 "${LXE_USER_ELF}")
endif()
add_custom_command(
  OUTPUT "${LXE_USER_ELF}"
  COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_USER_DIR}" "${SYSROOT_DIR}/System/var/lxe/rootfs/home"
  COMMAND ${CLANG_ENV} ${CLANG_EXECUTABLE}
    --target=x86_64-linux-gnu -Oz -Wall -Wextra -ffreestanding
    -fno-stack-protector -fno-pie -nostdlib -static -fuse-ld=lld -Wl,-s
    -o "${LXE_USER_ELF}" "${CMAKE_SOURCE_DIR}/bin/lxe/linux/user.c"
  ${LXE_USER_PERMISSIONS}
  DEPENDS "${CMAKE_SOURCE_DIR}/bin/lxe/linux/user.c"
  COMMENT "Building unprivileged Linux launcher for LXE"
  VERBATIM
)
# `aos` for Linux programs, just as independent.
set(LXE_AOS_ELF "${LXE_USER_DIR}/aos")
if(CMAKE_HOST_UNIX)
  set(LXE_AOS_PERMISSIONS COMMAND chmod 0755 "${LXE_AOS_ELF}")
endif()
add_custom_command(
  OUTPUT "${LXE_AOS_ELF}"
  COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_USER_DIR}"
  COMMAND ${CLANG_ENV} ${CLANG_EXECUTABLE}
    --target=x86_64-linux-gnu -Oz -Wall -Wextra -ffreestanding
    -fno-stack-protector -fno-pie -nostdlib -static -fuse-ld=lld -Wl,-s
    -o "${LXE_AOS_ELF}" "${CMAKE_SOURCE_DIR}/bin/lxe/linux/aos.c"
  ${LXE_AOS_PERMISSIONS}
  DEPENDS "${CMAKE_SOURCE_DIR}/bin/lxe/linux/aos.c" "${CMAKE_SOURCE_DIR}/libs/aos/help.inc"
  COMMENT "Building aos for Linux programs"
  VERBATIM
)
set(C_TOOLCHAIN_DEPS "${LXE_USER_ELF}" "${LXE_AOS_ELF}")

# Build the opt-in Linux ICD with the host's Linux libc and Vulkan headers.
# Keep its manifest outside the loader's default scan directories.
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux" AND CMAKE_HOST_SYSTEM_PROCESSOR MATCHES "^(x86_64|amd64|AMD64)$")
  # Debian uses this fallback after local account lookup. Hosts without
  # glibc NSS headers keep the original files-only guest configuration.
  find_path(LXE_NSS_INCLUDE_DIR NAMES nss.h)
  if(LXE_NSS_INCLUDE_DIR)
    set(LXE_NSS_DIR "${SYSROOT_DIR}/System/var/lxe/rootfs/usr/lib/x86_64-linux-gnu")
    set(LXE_NSS_SO "${LXE_NSS_DIR}/libnss_lxe.so.2")
    add_custom_command(
      OUTPUT "${LXE_NSS_SO}"
      COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_NSS_DIR}"
      COMMAND ${CLANG_EXECUTABLE} -std=c11 -O2 -Wall -Wextra -fPIC -shared
        -Wl,-z,defs,-soname,libnss_lxe.so.2,-s "-I${LXE_NSS_INCLUDE_DIR}"
        "${CMAKE_SOURCE_DIR}/bin/lxe/linux/nss.c" -o "${LXE_NSS_SO}"
      DEPENDS "${CMAKE_SOURCE_DIR}/bin/lxe/linux/nss.c"
      COMMENT "Building LXE desktop account lookup"
      VERBATIM
    )
    add_custom_target(lxe-nss DEPENDS "${LXE_NSS_SO}")
    list(APPEND C_TOOLCHAIN_DEPS "${LXE_NSS_SO}")
  endif()

  # The private desktop bus uses Debian's libsystemd0 and XCB runtime.
  # Keep the optional bridge separate from the freestanding user launcher.
  find_path(LXE_XCB_INCLUDE_DIR NAMES xcb/xcb.h)
  find_library(LXE_XCB_LIBRARY NAMES xcb PATH_SUFFIXES x86_64-linux-gnu)
  find_library(LXE_BUS_LIBRARY NAMES libsystemd.so.0 PATH_SUFFIXES x86_64-linux-gnu)
  if(LXE_XCB_INCLUDE_DIR AND LXE_XCB_LIBRARY AND LXE_BUS_LIBRARY)
    set(LXE_TRAY_SRC "${CMAKE_SOURCE_DIR}/bin/lxe/linux/tray")
    set(LXE_TRAY_ELF "${LXE_USER_DIR}/lxe-tray")
    set(LXE_SESSION_ELF "${LXE_USER_DIR}/lxe-tray-session")
    add_custom_command(
      OUTPUT "${LXE_TRAY_ELF}" "${LXE_SESSION_ELF}"
      COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_USER_DIR}"
      COMMAND ${CLANG_EXECUTABLE} -std=c11 -O2 -Wall -Wextra -s "-I${LXE_XCB_INCLUDE_DIR}"
        "${LXE_TRAY_SRC}/watcher.c" "${LXE_TRAY_SRC}/menu.c" "${LXE_XCB_LIBRARY}" "${LXE_BUS_LIBRARY}" -o "${LXE_TRAY_ELF}"
      COMMAND ${CLANG_EXECUTABLE} -std=c11 -O2 -Wall -Wextra -s
        "${LXE_TRAY_SRC}/session.c" "${LXE_TRAY_SRC}/graphics.c" -ldl -o "${LXE_SESSION_ELF}"
      COMMAND chmod 0755 "${LXE_TRAY_ELF}" "${LXE_SESSION_ELF}"
      DEPENDS "${LXE_TRAY_SRC}/session.c" "${LXE_TRAY_SRC}/graphics.c" "${LXE_TRAY_SRC}/watcher.c" "${LXE_TRAY_SRC}/bus.h"
        "${LXE_TRAY_SRC}/menu.c" "${LXE_TRAY_SRC}/menu.h"
      COMMENT "Building LXE StatusNotifierItem bridge"
      VERBATIM
    )
    # Links from Linux programs to the browser of the user.
    set(LXE_LINKS_SRC "${CMAKE_SOURCE_DIR}/bin/lxe/linux/links")
    set(LXE_LINKS_ELF "${LXE_USER_DIR}/xdg-open")
    set(LXE_LINKS_DIR "${SYSROOT_DIR}/System/var/lxe/rootfs/usr/local/share/applications")
    set(LXE_LINKS_FILES "${LXE_LINKS_DIR}/anyos-browser.desktop" "${LXE_LINKS_DIR}/anyos-installer.desktop" "${LXE_LINKS_DIR}/mimeapps.list")
    add_custom_command(
      OUTPUT "${LXE_LINKS_ELF}" ${LXE_LINKS_FILES}
      COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_USER_DIR}" "${LXE_LINKS_DIR}"
      COMMAND ${CLANG_EXECUTABLE} -std=c11 -O2 -Wall -Wextra -s "-I${LXE_XCB_INCLUDE_DIR}"
        "${LXE_LINKS_SRC}/main.c" "${LXE_XCB_LIBRARY}" -o "${LXE_LINKS_ELF}"
      COMMAND ${CMAKE_COMMAND} -E copy "${LXE_LINKS_SRC}/anyos-browser.desktop" "${LXE_LINKS_SRC}/anyos-installer.desktop" "${LXE_LINKS_SRC}/mimeapps.list" "${LXE_LINKS_DIR}/"
      COMMAND chmod 0755 "${LXE_LINKS_ELF}"
      DEPENDS "${LXE_LINKS_SRC}/main.c" "${LXE_LINKS_SRC}/anyos-browser.desktop" "${LXE_LINKS_SRC}/anyos-installer.desktop" "${LXE_LINKS_SRC}/mimeapps.list"
      COMMENT "Building LXE link opener"
      VERBATIM
    )
    list(APPEND C_TOOLCHAIN_DEPS "${LXE_LINKS_ELF}")

    # The session bus starts the Secret Service when a program asks for it.
    set(LXE_SECRETS_SRC "${CMAKE_SOURCE_DIR}/bin/lxe/linux/secrets")
    set(LXE_SECRETS_ELF "${LXE_USER_DIR}/lxe-secrets")
    set(LXE_SECRETS_DIR "${SYSROOT_DIR}/System/var/lxe/rootfs/usr/local/share/dbus-1/services")
    add_custom_command(
      OUTPUT "${LXE_SECRETS_ELF}" "${LXE_SECRETS_DIR}/org.freedesktop.secrets.service"
      COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_USER_DIR}" "${LXE_SECRETS_DIR}"
      COMMAND ${CLANG_EXECUTABLE} -std=c11 -O2 -Wall -Wextra -s "-I${LXE_XCB_INCLUDE_DIR}"
        "${LXE_SECRETS_SRC}/service.c" "${LXE_SECRETS_SRC}/store_x11.c"
        "${LXE_XCB_LIBRARY}" "${LXE_BUS_LIBRARY}" -o "${LXE_SECRETS_ELF}"
      COMMAND ${CMAKE_COMMAND} -E copy "${LXE_SECRETS_SRC}/org.freedesktop.secrets.service" "${LXE_SECRETS_DIR}/"
      COMMAND chmod 0755 "${LXE_SECRETS_ELF}"
      DEPENDS "${LXE_SECRETS_SRC}/service.c" "${LXE_SECRETS_SRC}/store_x11.c" "${LXE_SECRETS_SRC}/store.h"
        "${LXE_SECRETS_SRC}/org.freedesktop.secrets.service" "${LXE_TRAY_SRC}/bus.h"
      COMMENT "Building LXE Secret Service"
      VERBATIM
    )
    list(APPEND C_TOOLCHAIN_DEPS "${LXE_SECRETS_ELF}")

    # Sound for programs that use PulseAudio.
    set(LXE_SOUND_SRC "${CMAKE_SOURCE_DIR}/bin/lxe/linux/sound")
    set(LXE_SOUND_ELF "${LXE_USER_DIR}/lxe-sound")
    set(LXE_SOUND_FILES main.c server.c peer.c command.c info.c stream.c mixer.c convert.c wire.c device.c)
    list(TRANSFORM LXE_SOUND_FILES PREPEND "${LXE_SOUND_SRC}/")
    add_custom_command(
      OUTPUT "${LXE_SOUND_ELF}"
      COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_USER_DIR}"
      COMMAND ${CLANG_EXECUTABLE} -std=c11 -O2 -Wall -Wextra -s "-I${LXE_XCB_INCLUDE_DIR}"
        ${LXE_SOUND_FILES} "${LXE_XCB_LIBRARY}" -lm -o "${LXE_SOUND_ELF}"
      COMMAND chmod 0755 "${LXE_SOUND_ELF}"
      DEPENDS ${LXE_SOUND_FILES} "${LXE_SOUND_SRC}/server.h" "${LXE_SOUND_SRC}/convert.h"
        "${LXE_SOUND_SRC}/wire.h" "${LXE_SOUND_SRC}/device.h"
      COMMENT "Building LXE sound server"
      VERBATIM
    )
    list(APPEND C_TOOLCHAIN_DEPS "${LXE_SOUND_ELF}")

    add_custom_target(lxe-tray DEPENDS "${LXE_TRAY_ELF}" "${LXE_SESSION_ELF}" "${LXE_USER_ELF}")
    list(APPEND C_TOOLCHAIN_DEPS "${LXE_TRAY_ELF}" "${LXE_SESSION_ELF}")
  else()
    message(STATUS "LXE sound server, menu bar symbols and keyring disabled (install libxcb1-dev and libsystemd0)")
  endif()

  # Restricted offline IL dispatch requires only the Linux C runtime.
  set(LXE_GRID_SRC "${CMAKE_SOURCE_DIR}/bin/lxe/linux")
  set(LXE_GRID_ELF "${LXE_USER_DIR}/lxe-grid")
  add_custom_command(
    OUTPUT "${LXE_GRID_ELF}"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_USER_DIR}"
    COMMAND ${CLANG_EXECUTABLE} -std=c11 -O2 -Wall -Wextra -Wl,-s
      "${LXE_GRID_SRC}/compute/main.c" "${LXE_GRID_SRC}/compute/opencl.c"
      "${LXE_GRID_SRC}/vulkan/compute.c" -o "${LXE_GRID_ELF}"
    COMMAND chmod 0755 "${LXE_GRID_ELF}"
    DEPENDS "${LXE_GRID_SRC}/compute/main.c" "${LXE_GRID_SRC}/compute/opencl.c"
      "${LXE_GRID_SRC}/compute/opencl.h" "${LXE_GRID_SRC}/compute/grid_emit.h"
      "${LXE_GRID_SRC}/vulkan/compute.c" "${LXE_GRID_SRC}/vulkan/compute.h"
    COMMENT "Building LXE offline Grid compute launcher"
    VERBATIM
  )
  add_custom_target(lxe-grid DEPENDS "${LXE_GRID_ELF}")
  list(APPEND C_TOOLCHAIN_DEPS "${LXE_GRID_ELF}")

  # ALSA applications discover a plug PCM routed to the anyOS audio driver.
  find_path(LXE_ALSA_INCLUDE_DIR NAMES alsa/pcm_external.h)
  find_library(LXE_ASOUND_LIBRARY NAMES asound PATH_SUFFIXES x86_64-linux-gnu)
  if(LXE_ALSA_INCLUDE_DIR AND LXE_ASOUND_LIBRARY)
    set(LXE_ALSA_SRC "${CMAKE_SOURCE_DIR}/bin/lxe/linux/alsa")
    set(LXE_ALSA_ROOT "${SYSROOT_DIR}/System/var/lxe/rootfs")
    set(LXE_ALSA_FILES "${LXE_ALSA_ROOT}/usr/local/lib/libasound_module_pcm_anyos.so"
      "${LXE_ALSA_ROOT}/etc/alsa/conf.d/99-anyos.conf")
    add_custom_command(
      OUTPUT ${LXE_ALSA_FILES}
      COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_ALSA_ROOT}/usr/local/lib" "${LXE_ALSA_ROOT}/etc/alsa/conf.d"
      COMMAND ${CLANG_EXECUTABLE} -std=c11 -O2 -Wall -Wextra -DPIC -fPIC -shared
        -Wl,-z,defs -Wl,-s "-I${LXE_ALSA_INCLUDE_DIR}" "${LXE_ALSA_SRC}/pcm.c" "${LXE_ASOUND_LIBRARY}"
        -o "${LXE_ALSA_ROOT}/usr/local/lib/libasound_module_pcm_anyos.so"
      COMMAND ${CMAKE_COMMAND} -E copy "${LXE_ALSA_SRC}/99-anyos.conf" "${LXE_ALSA_ROOT}/etc/alsa/conf.d/99-anyos.conf"
      DEPENDS "${LXE_ALSA_SRC}/pcm.c" "${LXE_ALSA_SRC}/99-anyos.conf"
      COMMENT "Building LXE ALSA output plugin"
      VERBATIM
    )
    add_custom_target(lxe-alsa DEPENDS ${LXE_ALSA_FILES})
    list(APPEND C_TOOLCHAIN_DEPS ${LXE_ALSA_FILES})
  else()
    message(STATUS "LXE playback disabled (install libasound2-dev to enable it)")
  endif()
  find_path(LXE_VULKAN_INCLUDE_DIR NAMES vulkan/vk_icd.h HINTS "$ENV{VULKAN_SDK}/include")
  if(LXE_VULKAN_INCLUDE_DIR)
    set(LXE_ICD_SRC "${CMAKE_SOURCE_DIR}/bin/lxe/linux/vulkan")
    set(LXE_ICD_DIR "${SYSROOT_DIR}/System/var/lxe/rootfs/usr/local/lib")
    set(LXE_ICD_FILES "${LXE_ICD_DIR}/libanyos_vk.so" "${LXE_ICD_DIR}/anyos.json")
    add_custom_command(
      OUTPUT ${LXE_ICD_FILES}
      COMMAND ${CMAKE_COMMAND} -E make_directory "${LXE_ICD_DIR}"
      COMMAND ${CLANG_EXECUTABLE} -std=c11 -O2 -Wall -Wextra -fPIC -shared
        -fvisibility=hidden -Wl,-Bsymbolic -Wl,-z,defs -Wl,-s "-I${LXE_VULKAN_INCLUDE_DIR}"
        "${LXE_ICD_SRC}/icd.c" "${LXE_ICD_SRC}/compute.c" -o "${LXE_ICD_DIR}/libanyos_vk.so"
      COMMAND ${CMAKE_COMMAND} -E copy "${LXE_ICD_SRC}/anyos.json" "${LXE_ICD_DIR}/anyos.json"
      DEPENDS "${LXE_ICD_SRC}/icd.c" "${LXE_ICD_SRC}/compute.c" "${LXE_ICD_SRC}/compute.h"
        "${LXE_ICD_SRC}/../compute/grid_emit.h"
        "${LXE_ICD_SRC}/anyos.json" "${LXE_VULKAN_INCLUDE_DIR}/vulkan/vk_icd.h"
        "${LXE_VULKAN_INCLUDE_DIR}/vulkan/vulkan_core.h"
      COMMENT "Building experimental LXE Vulkan compute ICD"
      VERBATIM
    )
    add_custom_target(lxe-vulkan-icd DEPENDS ${LXE_ICD_FILES})
    list(APPEND C_TOOLCHAIN_DEPS ${LXE_ICD_FILES})
  else()
    message(STATUS "LXE Vulkan compute ICD disabled (missing Vulkan development headers)")
  endif()
endif()

# An update leaves /System/var alone. So the helpers of LXE also come in a
# place that it replaces, and lxed takes them from there.
set(LXE_HELPERS "${LXE_USER_ELF}" "${LXE_AOS_ELF}" ${LXE_TRAY_ELF} ${LXE_SESSION_ELF} ${LXE_SECRETS_ELF} ${LXE_SOUND_ELF} ${LXE_GRID_ELF} ${LXE_NSS_SO}
  ${LXE_LINKS_ELF} ${LXE_LINKS_FILES} "${CMAKE_SOURCE_DIR}/bin/lxe/linux/fonts/52-anyos-fonts.conf")
if(LXE_SECRETS_ELF)
  list(APPEND LXE_HELPERS "${LXE_SECRETS_DIR}/org.freedesktop.secrets.service")
endif()
if(LXE_ALSA_FILES)
  list(APPEND LXE_HELPERS "${LXE_ALSA_ROOT}/usr/local/lib/libasound_module_pcm_anyos.so")
endif()
foreach(helper IN LISTS LXE_HELPERS)
  get_filename_component(name "${helper}" NAME)
  set(shipped "${SYSROOT_DIR}/System/share/lxe/helpers/${name}")
  add_custom_command(
    OUTPUT "${shipped}"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/System/share/lxe/helpers"
    COMMAND ${CMAKE_COMMAND} -E copy "${helper}" "${shipped}"
    DEPENDS "${helper}"
    VERBATIM
  )
  list(APPEND C_TOOLCHAIN_DEPS "${shipped}")
endforeach()

set(LIBC64_DIR "${CMAKE_SOURCE_DIR}/libs/libc64")
set(LIBC64_A "${LIBC64_DIR}/libc64.a")
set(LIBC64_CRT0 "${LIBC64_DIR}/obj/crt0.o")
set(LIBC64_CRTI "${LIBC64_DIR}/obj/crti.o")
set(LIBC64_CRTN "${LIBC64_DIR}/obj/crtn.o")

add_custom_command(
  OUTPUT ${LIBC64_A} ${LIBC64_CRT0} ${LIBC64_CRTI} ${LIBC64_CRTN}
  COMMAND ${CLANG_ENV} ${MAKE_EXECUTABLE} -s -C ${LIBC64_DIR} clean CC=${CLANG_EXECUTABLE} AR=${LLVM_AR_EXECUTABLE} AS=${CLANG_EXECUTABLE}
  COMMAND ${CLANG_ENV} ${MAKE_EXECUTABLE} -s -j${NPROC} -C ${LIBC64_DIR} CC=${CLANG_EXECUTABLE} AR=${LLVM_AR_EXECUTABLE} AS=${CLANG_EXECUTABLE} EXTRA_CFLAGS=-w
  DEPENDS
    ${LIBC64_DIR}/Makefile
    ${LIBC64_DIR}/src/crt0.S
    ${LIBC64_DIR}/src/syscall.S
    ${LIBC64_DIR}/src/setjmp.S
    ${LIBC64_DIR}/src/crti.S
    ${LIBC64_DIR}/src/crtn.S
    ${LIBC64_DIR}/src/string.c
    ${LIBC64_DIR}/src/stdlib.c
    ${LIBC64_DIR}/src/stdio.c
    ${LIBC64_DIR}/src/unistd.c
    ${LIBC64_DIR}/src/ctype.c
    ${LIBC64_DIR}/src/signal.c
    ${LIBC64_DIR}/src/stat.c
    ${LIBC64_DIR}/src/time.c
    ${LIBC64_DIR}/src/math.c
    ${LIBC64_DIR}/src/mman.c
    ${LIBC64_DIR}/src/start.c
    ${LIBC64_DIR}/src/socket.c
    ${LIBC64_DIR}/src/stubs.c
    ${LIBC64_DIR}/src/pthread.c
  COMMENT "Building 64-bit C library (libc64.a)"
)

# Copy libc64 artifacts to sysroot
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/Libraries/libc64/lib/libc64.a
         ${SYSROOT_DIR}/Libraries/libc64/lib/crt0.o
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBC64_A} ${SYSROOT_DIR}/Libraries/libc64/lib/libc64.a
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBC64_CRT0} ${SYSROOT_DIR}/Libraries/libc64/lib/crt0.o
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBC64_CRT0} ${SYSROOT_DIR}/Libraries/libc64/lib/crt1.o
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBC64_CRTI} ${SYSROOT_DIR}/Libraries/libc64/lib/crti.o
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBC64_CRTN} ${SYSROOT_DIR}/Libraries/libc64/lib/crtn.o
  DEPENDS ${LIBC64_A} ${LIBC64_CRT0} ${LIBC64_CRTI} ${LIBC64_CRTN}
  COMMENT "Installing libc64 to sysroot"
)

# Copy libc64 headers to sysroot
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/Libraries/libc64/include/.stamp
  COMMAND ${CMAKE_COMMAND} -E copy_directory ${LIBC64_DIR}/include ${SYSROOT_DIR}/Libraries/libc64/include
  COMMAND ${CMAKE_COMMAND} -E touch ${SYSROOT_DIR}/Libraries/libc64/include/.stamp
  DEPENDS ${LIBC64_A}
  COMMENT "Installing 64-bit C headers to sysroot"
)

# ============================================================
# C++ Standard Library (libcxx — uses clang++, depends on libc64)
# ============================================================
set(LIBCXX_DIR "${CMAKE_SOURCE_DIR}/libs/libcxx")
set(LIBCXX_A "${LIBCXX_DIR}/libcxx.a")

add_custom_command(
  OUTPUT ${LIBCXX_A}
  COMMAND ${CLANG_ENV} ${MAKE_EXECUTABLE} -s -C ${LIBCXX_DIR} clean CXX=${CLANGXX_EXECUTABLE} AR=${LLVM_AR_EXECUTABLE}
  COMMAND ${CLANG_ENV} ${MAKE_EXECUTABLE} -s -j${NPROC} -C ${LIBCXX_DIR} CXX=${CLANGXX_EXECUTABLE} AR=${LLVM_AR_EXECUTABLE} EXTRA_CXXFLAGS=-w
  DEPENDS
    ${LIBC64_A}
    ${LIBCXX_DIR}/Makefile
    ${LIBCXX_DIR}/src/new.cpp
    ${LIBCXX_DIR}/src/iostream.cpp
  COMMENT "Building C++ standard library (libcxx.a)"
)

# Copy libcxx artifacts to sysroot
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/Libraries/libcxx/lib/libcxx.a
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBCXX_A} ${SYSROOT_DIR}/Libraries/libcxx/lib/libcxx.a
  DEPENDS ${LIBCXX_A}
  COMMENT "Installing libcxx.a to sysroot"
)

# Copy libcxx headers to sysroot
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/Libraries/libcxx/include/.stamp
  COMMAND ${CMAKE_COMMAND} -E copy_directory ${LIBCXX_DIR}/include ${SYSROOT_DIR}/Libraries/libcxx/include
  COMMAND ${CMAKE_COMMAND} -E touch ${SYSROOT_DIR}/Libraries/libcxx/include/.stamp
  DEPENDS ${LIBCXX_A}
  COMMENT "Installing C++ headers to sysroot"
)

# ============================================================
# Stack Unwinder (libunwind — depends on libc64)
# ============================================================
set(LIBUNWIND_DIR "${CMAKE_SOURCE_DIR}/libs/libunwind")
set(LIBUNWIND_A "${LIBUNWIND_DIR}/libunwind.a")

add_custom_command(
  OUTPUT ${LIBUNWIND_A}
  COMMAND ${CLANG_ENV} ${MAKE_EXECUTABLE} -s -C ${LIBUNWIND_DIR} clean CC=${CLANG_EXECUTABLE} AR=${LLVM_AR_EXECUTABLE} AS=${CLANG_EXECUTABLE}
  COMMAND ${CLANG_ENV} ${MAKE_EXECUTABLE} -s -j${NPROC} -C ${LIBUNWIND_DIR} CC=${CLANG_EXECUTABLE} AR=${LLVM_AR_EXECUTABLE} AS=${CLANG_EXECUTABLE} EXTRA_CFLAGS=-w
  DEPENDS
    ${LIBC64_A}
    ${LIBUNWIND_DIR}/Makefile
    ${LIBUNWIND_DIR}/src/unwind.c
    ${LIBUNWIND_DIR}/src/unwind_registers.S
    ${LIBUNWIND_DIR}/include/unwind.h
  COMMENT "Building stack unwinder (libunwind.a)"
)

# Copy libunwind to sysroot
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/Libraries/libcxx/lib/libunwind.a
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBUNWIND_A} ${SYSROOT_DIR}/Libraries/libcxx/lib/libunwind.a
  DEPENDS ${LIBUNWIND_A}
  COMMENT "Installing libunwind.a to sysroot"
)

# Copy libunwind headers to sysroot (unwind.h is needed by user code)
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/Libraries/libcxx/include/unwind.h
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBUNWIND_DIR}/include/unwind.h ${SYSROOT_DIR}/Libraries/libcxx/include/unwind.h
  DEPENDS ${LIBUNWIND_A}
  COMMENT "Installing unwind.h to sysroot"
)

# ============================================================
# C++ ABI Runtime (libc++abi — depends on libc64, libunwind, libcxx headers)
# ============================================================
set(LIBCXXABI_DIR "${CMAKE_SOURCE_DIR}/libs/libcxxabi")
set(LIBCXXABI_A "${LIBCXXABI_DIR}/libc++abi.a")

add_custom_command(
  OUTPUT ${LIBCXXABI_A}
  COMMAND ${CLANG_ENV} ${MAKE_EXECUTABLE} -s -C ${LIBCXXABI_DIR} clean CXX=${CLANGXX_EXECUTABLE} AR=${LLVM_AR_EXECUTABLE}
  COMMAND ${CLANG_ENV} ${MAKE_EXECUTABLE} -s -j${NPROC} -C ${LIBCXXABI_DIR} CXX=${CLANGXX_EXECUTABLE} AR=${LLVM_AR_EXECUTABLE} EXTRA_CXXFLAGS=-w
  DEPENDS
    ${LIBC64_A}
    ${LIBUNWIND_A}
    ${LIBCXXABI_DIR}/Makefile
    ${LIBCXXABI_DIR}/src/cxa_exception.cpp
    ${LIBCXXABI_DIR}/src/cxa_guard.cpp
    ${LIBCXXABI_DIR}/src/cxa_handlers.cpp
    ${LIBCXXABI_DIR}/src/cxa_rtti.cpp
    ${LIBCXXABI_DIR}/include/cxxabi.h
  COMMENT "Building C++ ABI runtime (libc++abi.a)"
)

# Copy libc++abi to sysroot
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/Libraries/libcxx/lib/libc++abi.a
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBCXXABI_A} ${SYSROOT_DIR}/Libraries/libcxx/lib/libc++abi.a
  DEPENDS ${LIBCXXABI_A}
  COMMENT "Installing libc++abi.a to sysroot"
)

# Copy cxxabi.h to sysroot
add_custom_command(
  OUTPUT ${SYSROOT_DIR}/Libraries/libcxx/include/cxxabi.h
  COMMAND ${CMAKE_COMMAND} -E copy ${LIBCXXABI_DIR}/include/cxxabi.h ${SYSROOT_DIR}/Libraries/libcxx/include/cxxabi.h
  DEPENDS ${LIBCXXABI_A}
  COMMENT "Installing cxxabi.h to sysroot"
)

# ============================================================
# GCC Cross-Compiler Detection (x86_64-anyos-gcc)
# ============================================================
# If the user has built the GCC cross-compiler (via scripts/build_gcc_toolchain.sh),
# detect it and install libgcc.a + toolchain binaries to the sysroot.
find_program(ANYOS_GCC NAMES x86_64-anyos-gcc
  HINTS "$ENV{HOME}/opt/anyos-toolchain/bin"
        "$ENV{ANYOS_TOOLCHAIN}/bin"
)
if(ANYOS_GCC)
  message(STATUS "Found x86_64-anyos-gcc: ${ANYOS_GCC}")
  get_filename_component(ANYOS_GCC_BIN_DIR "${ANYOS_GCC}" DIRECTORY)
  get_filename_component(ANYOS_GCC_PREFIX "${ANYOS_GCC_BIN_DIR}" DIRECTORY)

  # Detect libgcc.a location
  execute_process(
    COMMAND ${ANYOS_GCC} -print-libgcc-file-name
    OUTPUT_VARIABLE ANYOS_LIBGCC_PATH
    OUTPUT_STRIP_TRAILING_WHITESPACE
    ERROR_QUIET
  )

  if(EXISTS "${ANYOS_LIBGCC_PATH}")
    message(STATUS "Found libgcc.a: ${ANYOS_LIBGCC_PATH}")

    # Copy libgcc.a to sysroot
    add_custom_command(
      OUTPUT ${SYSROOT_DIR}/Libraries/libc64/lib/libgcc.a
      COMMAND ${CMAKE_COMMAND} -E copy ${ANYOS_LIBGCC_PATH} ${SYSROOT_DIR}/Libraries/libc64/lib/libgcc.a
      DEPENDS ${ANYOS_LIBGCC_PATH}
      COMMENT "Installing libgcc.a to sysroot"
    )
    set(LIBGCC_SYSROOT_DEP ${SYSROOT_DIR}/Libraries/libc64/lib/libgcc.a)
  else()
    message(STATUS "libgcc.a not found at ${ANYOS_LIBGCC_PATH} — skipping")
    set(LIBGCC_SYSROOT_DEP "")
  endif()

  # Check for Stage 2 native compiler (built to run ON anyOS)
  set(NATIVE_TOOLCHAIN_DIR "$ENV{HOME}/build/anyos-toolchain/native-toolchain")
  set(NATIVE_TOOL_NAMES "")
  if(IS_DIRECTORY "${NATIVE_TOOLCHAIN_DIR}/bin")
    message(STATUS "Found native GCC toolchain at ${NATIVE_TOOLCHAIN_DIR}")
    file(GLOB NATIVE_BINS "${NATIVE_TOOLCHAIN_DIR}/bin/*")
    foreach(NATIVE_BIN ${NATIVE_BINS})
      get_filename_component(TOOL_NAME "${NATIVE_BIN}" NAME)
      list(APPEND NATIVE_TOOL_NAMES ${TOOL_NAME})
    endforeach()
  endif()

  # Install GCC toolchain binaries to /System/Toolchain/bin/ on disk
  # Skip cross-compiler binaries when native (ELF64) versions exist
  set(ANYOS_TOOLCHAIN_BINS gcc g++ as ld ar nm objdump objcopy ranlib strip)
  set(TOOLCHAIN_SYSROOT_DEPS "")
  foreach(TOOL ${ANYOS_TOOLCHAIN_BINS})
    if("${TOOL}" IN_LIST NATIVE_TOOL_NAMES)
      # Native version will be installed below — skip cross-compiler version
      continue()
    endif()
    set(TOOL_PATH "${ANYOS_GCC_BIN_DIR}/x86_64-anyos-${TOOL}${CMAKE_EXECUTABLE_SUFFIX}")
    if(EXISTS "${TOOL_PATH}")
      set(DEST "${SYSROOT_DIR}/System/Toolchain/bin/${TOOL}")
      add_custom_command(
        OUTPUT ${DEST}
        COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/Toolchain/bin
        COMMAND ${CMAKE_COMMAND} -E copy ${TOOL_PATH} ${DEST}
        DEPENDS ${TOOL_PATH}
        COMMENT "Installing ${TOOL} to /System/Toolchain/bin/"
      )
      list(APPEND TOOLCHAIN_SYSROOT_DEPS ${DEST})
    endif()
  endforeach()

  # Copy the linker script for the toolchain
  add_custom_command(
    OUTPUT ${SYSROOT_DIR}/System/Toolchain/lib/link.ld
    COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/Toolchain/lib
    COMMAND ${CMAKE_COMMAND} -E copy ${LIBC64_DIR}/link.ld ${SYSROOT_DIR}/System/Toolchain/lib/link.ld
    DEPENDS ${LIBC64_DIR}/link.ld
    COMMENT "Installing linker script to /System/Toolchain/lib/"
  )
  list(APPEND TOOLCHAIN_SYSROOT_DEPS ${SYSROOT_DIR}/System/Toolchain/lib/link.ld)

  # Install native (ELF64) binaries — these run ON anyOS
  if(IS_DIRECTORY "${NATIVE_TOOLCHAIN_DIR}/bin")
    file(GLOB NATIVE_BINS "${NATIVE_TOOLCHAIN_DIR}/bin/*")
    foreach(NATIVE_BIN ${NATIVE_BINS})
      get_filename_component(TOOL_NAME "${NATIVE_BIN}" NAME)
      set(DEST "${SYSROOT_DIR}/System/Toolchain/bin/${TOOL_NAME}")
      add_custom_command(
        OUTPUT ${DEST}
        COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/Toolchain/bin
        COMMAND ${CMAKE_COMMAND} -E copy ${NATIVE_BIN} ${DEST}
        DEPENDS ${NATIVE_BIN}
        COMMENT "Installing native ${TOOL_NAME} to /System/Toolchain/bin/"
      )
      list(APPEND TOOLCHAIN_SYSROOT_DEPS ${DEST})
    endforeach()
    # Install cc1/cc1plus to libexec on disk
    file(GLOB_RECURSE NATIVE_LIBEXEC "${NATIVE_TOOLCHAIN_DIR}/libexec/*")
    foreach(NATIVE_LE ${NATIVE_LIBEXEC})
      get_filename_component(LE_NAME "${NATIVE_LE}" NAME)
      set(DEST "${SYSROOT_DIR}/System/Toolchain/libexec/${LE_NAME}")
      add_custom_command(
        OUTPUT ${DEST}
        COMMAND ${CMAKE_COMMAND} -E make_directory ${SYSROOT_DIR}/System/Toolchain/libexec
        COMMAND ${CMAKE_COMMAND} -E copy ${NATIVE_LE} ${DEST}
        DEPENDS ${NATIVE_LE}
        COMMENT "Installing native ${LE_NAME} to /System/Toolchain/libexec/"
      )
      list(APPEND TOOLCHAIN_SYSROOT_DEPS ${DEST})
    endforeach()
  endif()

else()
  message(STATUS "x86_64-anyos-gcc not found — GCC toolchain will not be installed to sysroot")
  message(STATUS "  Run scripts/build_gcc_toolchain.sh to build it")
  set(LIBGCC_SYSROOT_DEP "")
  set(TOOLCHAIN_SYSROOT_DEPS "")
endif()

# Aggregate dependency list for 64-bit toolchain
set(CXX_TOOLCHAIN_DEPS
  ${SYSROOT_DIR}/Libraries/libc64/lib/libc64.a
  ${SYSROOT_DIR}/Libraries/libc64/lib/crt0.o
  ${SYSROOT_DIR}/Libraries/libc64/include/.stamp
  ${SYSROOT_DIR}/Libraries/libcxx/lib/libcxx.a
  ${SYSROOT_DIR}/Libraries/libcxx/include/.stamp
  ${SYSROOT_DIR}/Libraries/libcxx/lib/libunwind.a
  ${SYSROOT_DIR}/Libraries/libcxx/include/unwind.h
  ${SYSROOT_DIR}/Libraries/libcxx/lib/libc++abi.a
  ${SYSROOT_DIR}/Libraries/libcxx/include/cxxabi.h
  ${LIBGCC_SYSROOT_DEP}
  ${TOOLCHAIN_SYSROOT_DEPS}
)
