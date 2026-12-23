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
  if(NOT MXE_CLANG)
    set(MXE_READY OFF)
    message(STATUS "MXE: no macOS runtime, missing: clang")
  elseif(NOT MXE_READY)
    message(STATUS "MXE: no macOS runtime, missing: rustup target add --toolchain stable ${MXE_TARGET}")
  endif()
endif()
if(MXE_READY)
  file(GLOB_RECURSE MXE_FILES CONFIGURE_DEPENDS
       "${MXE_SOURCE}/src/*" "${CMAKE_SOURCE_DIR}/libs/libmacho/src/*.rs"
       "${CMAKE_SOURCE_DIR}/libs/libimage/src/*.rs" "${CMAKE_SOURCE_DIR}/third_party/mimalloc/*.[ch]")
  add_custom_command(
    OUTPUT "${MXE_HOST}"
    # Paths of the builder do not belong into the image.
    COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${MXE_CLANG}"
            "RUSTFLAGS=--remap-path-prefix=${CMAKE_SOURCE_DIR}=/src --remap-path-prefix=$ENV{HOME}=/home"
            "${MXE_RUSTUP}" run stable cargo build --release --locked --target ${MXE_TARGET}
            --config profile.release.strip=true
            --target-dir "${CMAKE_BINARY_DIR}/mxe-host"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/System/mxe/bin"
    COMMAND ${CMAKE_COMMAND} -E copy
            "${CMAKE_BINARY_DIR}/mxe-host/${MXE_TARGET}/release/mxe-host" "${MXE_HOST}"
    DEPENDS ${MXE_FILES} "${MXE_SOURCE}/build.rs" "${MXE_SOURCE}/Cargo.toml" "${MXE_SOURCE}/Cargo.lock"
            "${MXE_SOURCE}/.cargo/config.toml" "${CMAKE_SOURCE_DIR}/libs/libmacho/Cargo.toml"
    WORKING_DIRECTORY "${MXE_SOURCE}"
    COMMENT "Building the MXE runtime for macOS programs"
    VERBATIM
  )
  add_custom_target(mxe-host DEPENDS "${MXE_HOST}")
  list(APPEND RUST_USER_BINS "${MXE_HOST}")

  # Libraries that macOS programs load. They are Mach-O files.
  find_package(Python3 3.9 REQUIRED COMPONENTS Interpreter)
  find_program(MXE_LINKER ld64.lld)
  find_program(MXE_NM llvm-nm)
  set(MXE_ROOT "${SYSROOT_DIR}/System/mxe/root")
  set(MXE_LIBRARIES "${MXE_ROOT}/usr/lib/libc++.1.dylib" "${MXE_ROOT}/usr/lib/libc++abi.dylib"
                    "${MXE_ROOT}/usr/lib/libobjc.A.dylib" "${MXE_ROOT}/usr/lib/system/libunwind.dylib"
                    "${MXE_ROOT}/usr/lib/system/libsystem_blocks.dylib" "${MXE_ROOT}/usr/lib/system/libdispatch.dylib"
                    "${MXE_ROOT}/usr/lib/libicucore.A.dylib"
                    "${MXE_ROOT}/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation"
                    "${MXE_ROOT}/System/Library/Frameworks/Foundation.framework/Foundation"
                    "${MXE_ROOT}/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics"
                    "${MXE_ROOT}/System/Library/Frameworks/CoreText.framework/CoreText"
                    "${MXE_ROOT}/System/Library/Frameworks/AppKit.framework/AppKit")
  if(MXE_CLANG AND MXE_LINKER AND MXE_NM)
    set(MXE_LLVM "${CMAKE_SOURCE_DIR}/third_party/llvm-runtimes")
    file(GLOB_RECURSE MXE_LIBRARY_FILES CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/system/mxe/include/*.h"
         "${CMAKE_SOURCE_DIR}/system/mxe/objc/*"
         "${CMAKE_SOURCE_DIR}/system/mxe/dispatch/*" "${CMAKE_SOURCE_DIR}/system/mxe/foundation/*" "${CMAKE_SOURCE_DIR}/system/mxe/graphics/*" "${CMAKE_SOURCE_DIR}/system/mxe/imageio/*" "${CMAKE_SOURCE_DIR}/system/mxe/text/*" "${CMAKE_SOURCE_DIR}/system/mxe/appkit/*" "${CMAKE_SOURCE_DIR}/system/mxe/small/*"
         "${CMAKE_SOURCE_DIR}/system/mxe/curl/*" "${CMAKE_SOURCE_DIR}/third_party/curl/*" "${CMAKE_SOURCE_DIR}/third_party/zlib/*" "${CMAKE_SOURCE_DIR}/third_party/bearssl/src/*" "${CMAKE_SOURCE_DIR}/third_party/bearssl/inc/*"
         "${CMAKE_SOURCE_DIR}/third_party/icu/*" "${CMAKE_SOURCE_DIR}/third_party/corefoundation/*"
         "${MXE_LLVM}/*.cpp" "${MXE_LLVM}/*.c" "${MXE_LLVM}/*.S" "${MXE_LLVM}/*.h" "${MXE_LLVM}/*.hpp")
    add_custom_command(
      OUTPUT ${MXE_LIBRARIES}
      COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${MXE_CLANG}" "MXE_LINKER=${MXE_LINKER}" "MXE_NM=${MXE_NM}"
              "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/system/mxe/libraries.py"
              "${MXE_LLVM}" "${CMAKE_BINARY_DIR}/mxe-libraries" "${MXE_ROOT}"
      DEPENDS ${MXE_LIBRARY_FILES} "${CMAKE_SOURCE_DIR}/system/mxe/libraries.py"
      COMMENT "Building the C++ and Objective-C libraries for macOS programs"
      VERBATIM
    )
    add_custom_target(mxe-libraries DEPENDS ${MXE_LIBRARIES})
    list(APPEND RUST_USER_BINS ${MXE_LIBRARIES})
  else()
    message(STATUS "MXE: no libraries for macOS programs, missing: clang, ld64.lld or llvm-nm")
    file(REMOVE ${MXE_LIBRARIES})
  endif()
elseif(EXISTS "${MXE_HOST}")
  # A build tree that had the runtime before must not ship an old one.
  file(REMOVE "${MXE_HOST}")
endif()
