# The macOS runtime is an ordinary static Linux program for the kernel's MXE
# processes. Rust needs its musl target once:
#   rustup target add x86_64-unknown-linux-musl
option(ANYOS_MXE_RUNTIME "Include the MXE runtime for macOS programs" ON)
set(MXE_SOURCE "${CMAKE_SOURCE_DIR}/system/mxe/runtime")
set(MXE_HOST "${SYSROOT_DIR}/System/mxe/bin/mxe-host")
set(MXE_TARGET x86_64-unknown-linux-musl)
set(MXE_READY OFF)
if(ANYOS_MXE_RUNTIME AND ANYOS_ARCH STREQUAL "x86_64")
  find_program(MXE_RUSTUP rustup HINTS "$ENV{USERPROFILE}/.cargo/bin" "$ENV{HOME}/.cargo/bin")
  if(MXE_RUSTUP)
    execute_process(COMMAND "${MXE_RUSTUP}" target list --toolchain stable --installed
                    OUTPUT_VARIABLE MXE_TARGETS ERROR_QUIET)
    if(MXE_TARGETS MATCHES "${MXE_TARGET}")
      set(MXE_READY ON)
    endif()
  endif()
  # The allocator of the runtime is C.
  find_program(MXE_CLANG clang)
  if(MXE_CLANG)
    execute_process(COMMAND "${MXE_CLANG}" -dumpversion OUTPUT_VARIABLE MXE_CLANG_VERSION
                    OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET)
  endif()
  if(NOT MXE_CLANG)
    set(MXE_READY OFF)
    message(STATUS "MXE: no macOS runtime, missing: clang")
  elseif(MXE_CLANG_VERSION VERSION_LESS 19)
    # libc++ in third_party/llvm-runtimes needs it.
    set(MXE_READY OFF)
    message(STATUS "MXE: no macOS runtime, missing: clang 19 or newer (found ${MXE_CLANG_VERSION})")
  elseif(NOT MXE_READY)
    message(STATUS "MXE: no macOS runtime, missing: rustup target add --toolchain stable ${MXE_TARGET}")
  endif()
endif()
# Programs for Apple processors need the translator, whose sources are
# downloaded once.
option(ANYOS_MXE_ARM64 "Run macOS programs for Apple processors" ON)
# OpenGL is Mesa on the processor. Its sources and LLVM's are downloaded once,
# and the first build takes long.
option(ANYOS_MXE_OPENGL "OpenGL and Metal for macOS programs" ON)
if(MXE_READY)
  find_package(Python3 3.9 REQUIRED COMPONENTS Interpreter)
  set(MXE_A64)
  set(MXE_A64_FILE)
  if(ANYOS_MXE_ARM64)
    set(MXE_A64 "${CMAKE_BINARY_DIR}/mxe-a64")
    set(MXE_A64_FILE "${MXE_A64}/liba64.a")
    file(GLOB_RECURSE MXE_A64_SOURCES CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/libs/liba64/*")
    add_custom_command(
      OUTPUT "${MXE_A64_FILE}"
      COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${MXE_CLANG}" "PYTHONDONTWRITEBYTECODE=1"
              "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_a64.py" "${MXE_A64}" --musl --jobs ${ANYOS_HEAVY_JOBS}
      COMMAND ${CMAKE_COMMAND} -E touch "${MXE_A64_FILE}"
      DEPENDS "${CMAKE_SOURCE_DIR}/scripts/build_a64.py" "${CMAKE_SOURCE_DIR}/system/mxe/libraries.py" ${MXE_A64_SOURCES}
      COMMENT "Building the ARM64 translator for macOS programs"
      JOB_POOL heavy
      VERBATIM
    )
  endif()
  set(MXE_MESA)
  set(MXE_MESA_FILE)
  set(MXE_METAL)
  set(MXE_METAL_FILE)
  set(MXE_VENUS)
  if(ANYOS_MXE_OPENGL)
    set(MXE_MESA "${CMAKE_BINARY_DIR}/mxe-mesa")
    set(MXE_MESA_FILE "${MXE_MESA}/libmesa.a")
    add_custom_command(
      OUTPUT "${MXE_MESA_FILE}"
      COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${MXE_CLANG}" "PYTHONDONTWRITEBYTECODE=1"
              "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_mxe_mesa.py" "${MXE_MESA}" --jobs ${ANYOS_HEAVY_JOBS}
      COMMAND ${CMAKE_COMMAND} -E touch "${MXE_MESA_FILE}"
      DEPENDS "${CMAKE_SOURCE_DIR}/scripts/build_mxe_mesa.py" "${CMAKE_SOURCE_DIR}/scripts/build_a64.py" "${CMAKE_SOURCE_DIR}/system/mxe/msl/clang.patch" "${CMAKE_SOURCE_DIR}/system/mxe/gl/zink.patch"
      COMMENT "Building OpenGL and Vulkan for macOS programs"
      JOB_POOL heavy
      VERBATIM
    )
    set(MXE_VENUS "${CMAKE_BINARY_DIR}/mxe-venus")
    set(MXE_VENUS_FILE "${MXE_VENUS}/libvenus.a")
    file(GLOB MXE_VENUS_SOURCES CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/scripts/lxe-mesa/*")
    add_custom_command(
      OUTPUT "${MXE_VENUS_FILE}"
      COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${MXE_CLANG}" "PYTHONDONTWRITEBYTECODE=1"
              "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_mxe_venus.py" "${MXE_VENUS}" --jobs ${ANYOS_HEAVY_JOBS}
      COMMAND ${CMAKE_COMMAND} -E touch "${MXE_VENUS_FILE}"
      DEPENDS "${CMAKE_SOURCE_DIR}/scripts/build_mxe_venus.py" "${CMAKE_SOURCE_DIR}/scripts/build_a64.py" ${MXE_VENUS_SOURCES}
      COMMENT "Building the way to a graphics card for macOS programs"
      JOB_POOL heavy
      VERBATIM
    )
    set(MXE_METAL "${CMAKE_BINARY_DIR}/mxe-metal")
    set(MXE_METAL_FILE "${MXE_METAL}/libmetal.a")
    file(GLOB MXE_METAL_SOURCES CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/system/mxe/metal/*" "${CMAKE_SOURCE_DIR}/system/mxe/msl/*")
    add_custom_command(
      OUTPUT "${MXE_METAL_FILE}"
      COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${MXE_CLANG}" "PYTHONDONTWRITEBYTECODE=1"
              "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_mxe_metal.py" "${MXE_METAL}" "${MXE_MESA}" "${MXE_VENUS}"
      DEPENDS "${CMAKE_SOURCE_DIR}/scripts/build_mxe_metal.py" "${MXE_MESA_FILE}" "${MXE_VENUS_FILE}" ${MXE_METAL_SOURCES}
      COMMENT "Building Metal for macOS programs"
      VERBATIM
    )
  endif()
  set(MXE_VIDEO "${CMAKE_BINARY_DIR}/mxe-video")
  set(MXE_VIDEO_FILE "${MXE_VIDEO}/libvideo.a")
  file(GLOB MXE_VIDEO_SOURCES CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/system/mxe/video/*")
  add_custom_command(
    OUTPUT "${MXE_VIDEO_FILE}"
    COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${MXE_CLANG}" "PYTHONDONTWRITEBYTECODE=1"
            "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_mxe_video.py" "${MXE_VIDEO}" --jobs ${ANYOS_HEAVY_JOBS}
    DEPENDS "${CMAKE_SOURCE_DIR}/scripts/build_mxe_video.py" "${CMAKE_SOURCE_DIR}/scripts/build_a64.py"
            "${CMAKE_SOURCE_DIR}/third_party/openh264/openh264-2.6.0-encoder.tar.xz" ${MXE_VIDEO_SOURCES}
    COMMENT "Building the decoders and encoders for films of macOS programs"
    JOB_POOL heavy
    VERBATIM
  )
  file(GLOB_RECURSE MXE_FILES CONFIGURE_DEPENDS
       "${MXE_SOURCE}/src/*" "${CMAKE_SOURCE_DIR}/libs/libmacho/src/*.rs" "${CMAKE_SOURCE_DIR}/libs/libuserdirs/src/*.rs"
       "${CMAKE_SOURCE_DIR}/libs/libimage/src/*.rs" "${CMAKE_SOURCE_DIR}/libs/libpdf/src/*.rs" "${CMAKE_SOURCE_DIR}/third_party/mimalloc/*.[ch]" "${CMAKE_SOURCE_DIR}/libs/libfasttext/*.c" "${CMAKE_SOURCE_DIR}/libs/libraster/*.[ch]" "${CMAKE_SOURCE_DIR}/libs/aos/*.inc")
  # A new sysroot needs the licence texts even when both libraries are built.
  set(MXE_LICENSES)
  foreach(_mxe_part IN LISTS MXE_A64 MXE_MESA MXE_VENUS MXE_VIDEO)
    list(APPEND MXE_LICENSES COMMAND ${CMAKE_COMMAND} -E copy_directory
         "${_mxe_part}/licenses" "${SYSROOT_DIR}/System/mxe/licenses")
  endforeach()
  add_custom_command(
    OUTPUT "${MXE_HOST}"
    # Paths of the builder do not belong into the image.
    COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${MXE_CLANG}" "MXE_A64=${MXE_A64}" "MXE_MESA=${MXE_MESA}" "MXE_METAL=${MXE_METAL}" "MXE_VIDEO=${MXE_VIDEO}"
            "RUSTFLAGS=--remap-path-prefix=${CMAKE_SOURCE_DIR}=/src --remap-path-prefix=$ENV{HOME}=/home"
            "${MXE_RUSTUP}" run stable cargo build --release --locked --target ${MXE_TARGET}
            --config profile.release.strip=true
            --target-dir "${CMAKE_BINARY_DIR}/mxe-host"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/System/mxe/bin"
    COMMAND ${CMAKE_COMMAND} -E copy
            "${CMAKE_BINARY_DIR}/mxe-host/${MXE_TARGET}/release/mxe-host" "${MXE_HOST}"
    ${MXE_LICENSES}
    DEPENDS ${MXE_FILES} ${MXE_A64_FILE} ${MXE_MESA_FILE} ${MXE_METAL_FILE} ${MXE_VIDEO_FILE} "${MXE_SOURCE}/build.rs" "${MXE_SOURCE}/Cargo.toml" "${MXE_SOURCE}/Cargo.lock"
            "${MXE_SOURCE}/.cargo/config.toml" "${CMAKE_SOURCE_DIR}/libs/libmacho/Cargo.toml"
    WORKING_DIRECTORY "${MXE_SOURCE}"
    COMMENT "Building the MXE runtime for macOS programs"
    VERBATIM
  )
  add_custom_target(mxe-host DEPENDS "${MXE_HOST}")
  list(APPEND RUST_USER_BINS "${MXE_HOST}")

  # Libraries that macOS programs load. They are Mach-O files.
  find_program(MXE_LINKER ld64.lld)
  find_program(MXE_NM llvm-nm)
  set(MXE_PARTS usr/share/zoneinfo/UTC
                usr/lib/libc++.1.dylib usr/lib/libc++abi.dylib usr/lib/libobjc.A.dylib usr/lib/libicucore.A.dylib
                usr/lib/system/libunwind.dylib usr/lib/system/libsystem_blocks.dylib usr/lib/system/libdispatch.dylib)
  foreach(NAME CoreFoundation Foundation CoreGraphics CoreText AppKit)
    list(APPEND MXE_PARTS "System/Library/Frameworks/${NAME}.framework/${NAME}")
  endforeach()
  # One tree for each processor that programs are made for.
  set(MXE_ROOT_x86_64 "${SYSROOT_DIR}/System/mxe/root")
  set(MXE_ROOT_arm64 "${SYSROOT_DIR}/System/mxe/root-arm64")
  set(MXE_PROCESSORS x86_64)
  if(ANYOS_MXE_ARM64)
    list(APPEND MXE_PROCESSORS arm64)
  else()
    # A build tree that had it before must not ship an old one.
    file(REMOVE_RECURSE "${MXE_ROOT_arm64}")
  endif()
  if(MXE_CLANG AND MXE_LINKER AND MXE_NM)
    set(MXE_LLVM "${CMAKE_SOURCE_DIR}/third_party/llvm-runtimes")
    file(GLOB_RECURSE MXE_LIBRARY_FILES CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/system/mxe/include/*.h"
         "${CMAKE_SOURCE_DIR}/system/mxe/objc/*" "${CMAKE_SOURCE_DIR}/system/mxe/system/*"
         "${CMAKE_SOURCE_DIR}/system/mxe/dispatch/*" "${CMAKE_SOURCE_DIR}/system/mxe/foundation/*" "${CMAKE_SOURCE_DIR}/system/mxe/graphics/*" "${CMAKE_SOURCE_DIR}/system/mxe/imageio/*" "${CMAKE_SOURCE_DIR}/system/mxe/quartz/*" "${CMAKE_SOURCE_DIR}/system/mxe/text/*" "${CMAKE_SOURCE_DIR}/system/mxe/appkit/*" "${CMAKE_SOURCE_DIR}/system/mxe/small/*" "${CMAKE_SOURCE_DIR}/system/mxe/opengl/*"
         "${CMAKE_SOURCE_DIR}/system/mxe/curl/*" "${CMAKE_SOURCE_DIR}/system/mxe/xml/*" "${CMAKE_SOURCE_DIR}/system/mxe/ffi/*" "${CMAKE_SOURCE_DIR}/third_party/libxml2/*" "${CMAKE_SOURCE_DIR}/third_party/libxslt/*" "${CMAKE_SOURCE_DIR}/third_party/libffi/*" "${CMAKE_SOURCE_DIR}/third_party/sqlite/*" "${CMAKE_SOURCE_DIR}/third_party/curl/*" "${CMAKE_SOURCE_DIR}/third_party/zlib/*" "${CMAKE_SOURCE_DIR}/third_party/bearssl/src/*" "${CMAKE_SOURCE_DIR}/third_party/bearssl/inc/*"
         "${CMAKE_SOURCE_DIR}/third_party/icu/*" "${CMAKE_SOURCE_DIR}/third_party/corefoundation/*"
         "${CMAKE_SOURCE_DIR}/third_party/dash/*" "${CMAKE_SOURCE_DIR}/third_party/toybox/*" "${CMAKE_SOURCE_DIR}/third_party/bzip2/*" "${CMAKE_SOURCE_DIR}/third_party/ffmpeg/*" "${CMAKE_SOURCE_DIR}/system/mxe/codec/*" "${CMAKE_SOURCE_DIR}/system/mxe/lib/*" "${CMAKE_SOURCE_DIR}/system/mxe/clapack/*" "${CMAKE_SOURCE_DIR}/system/mxe/cxx/*" "${CMAKE_SOURCE_DIR}/system/mxe/terminal/*" "${CMAKE_SOURCE_DIR}/system/mxe/programs/*"
         "${MXE_LLVM}/*.cpp" "${MXE_LLVM}/*.c" "${MXE_LLVM}/*.S" "${MXE_LLVM}/*.h" "${MXE_LLVM}/*.hpp")
    set(MXE_LIBRARIES)
    foreach(PROCESSOR IN LISTS MXE_PROCESSORS)
      list(TRANSFORM MXE_PARTS PREPEND "${MXE_ROOT_${PROCESSOR}}/" OUTPUT_VARIABLE MXE_PROCESSOR_LIBRARIES)
      add_custom_command(
        OUTPUT ${MXE_PROCESSOR_LIBRARIES}
        COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${MXE_CLANG}" "MXE_LINKER=${MXE_LINKER}" "MXE_NM=${MXE_NM}" "MXE_ARCH=${PROCESSOR}"
                "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/system/mxe/libraries.py"
                "${MXE_LLVM}" "${CMAKE_BINARY_DIR}/mxe-libraries-${PROCESSOR}" "${MXE_ROOT_${PROCESSOR}}"
        DEPENDS ${MXE_LIBRARY_FILES} "${CMAKE_SOURCE_DIR}/system/mxe/libraries.py"
                "${CMAKE_SOURCE_DIR}/tools/symbols.py" "${CMAKE_SOURCE_DIR}/sysroot/System/media/ico.pak"
        COMMENT "Building the system libraries for macOS programs (${PROCESSOR})"
        JOB_POOL heavy
        VERBATIM
      )
      list(APPEND MXE_LIBRARIES ${MXE_PROCESSOR_LIBRARIES})
    endforeach()
    add_custom_target(mxe-libraries DEPENDS ${MXE_LIBRARIES})
    list(APPEND RUST_USER_BINS ${MXE_LIBRARIES})
  else()
    message(STATUS "MXE: no libraries for macOS programs, missing: clang, ld64.lld or llvm-nm")
    file(REMOVE_RECURSE "${MXE_ROOT_x86_64}" "${MXE_ROOT_arm64}")
  endif()
elseif(EXISTS "${MXE_HOST}")
  # A build tree that had the runtime before must not ship an old one.
  file(REMOVE "${MXE_HOST}")
endif()
