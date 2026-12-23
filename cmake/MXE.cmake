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
  if(NOT MXE_READY)
    message(STATUS "MXE: no macOS runtime, missing: rustup target add --toolchain stable ${MXE_TARGET}")
  endif()
endif()
if(MXE_READY)
  file(GLOB_RECURSE MXE_FILES CONFIGURE_DEPENDS
       "${MXE_SOURCE}/src/*" "${CMAKE_SOURCE_DIR}/libs/libmacho/src/*.rs")
  add_custom_command(
    OUTPUT "${MXE_HOST}"
    # Paths of the builder do not belong into the image.
    COMMAND ${CMAKE_COMMAND} -E env
            "RUSTFLAGS=--remap-path-prefix=${CMAKE_SOURCE_DIR}=/src --remap-path-prefix=$ENV{HOME}=/home"
            "${MXE_RUSTUP}" run stable cargo build --release --locked --target ${MXE_TARGET}
            --config profile.release.strip=true
            --target-dir "${CMAKE_BINARY_DIR}/mxe-host"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/System/mxe/bin"
    COMMAND ${CMAKE_COMMAND} -E copy
            "${CMAKE_BINARY_DIR}/mxe-host/${MXE_TARGET}/release/mxe-host" "${MXE_HOST}"
    DEPENDS ${MXE_FILES} "${MXE_SOURCE}/Cargo.toml" "${MXE_SOURCE}/Cargo.lock"
            "${MXE_SOURCE}/.cargo/config.toml" "${CMAKE_SOURCE_DIR}/libs/libmacho/Cargo.toml"
    WORKING_DIRECTORY "${MXE_SOURCE}"
    COMMENT "Building the MXE runtime for macOS programs"
    VERBATIM
  )
  add_custom_target(mxe-host DEPENDS "${MXE_HOST}")
  list(APPEND RUST_USER_BINS "${MXE_HOST}")
elseif(EXISTS "${MXE_HOST}")
  # A build tree that had the runtime before must not ship an old one.
  file(REMOVE "${MXE_HOST}")
endif()
