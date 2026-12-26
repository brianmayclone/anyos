# The graphics service computes Vulkan for programs of every kind, see
# docs/graphics-api.md. It is one static Linux program for the kernel's LXE
# processes. Its sources and LLVM's are downloaded once, and the first build
# takes long. Finished builds are kept in the user's cache.
option(ANYOS_GRAPHICS_SERVICE "Include the graphics service" ON)
if(NOT ANYOS_GRAPHICS_SERVICE OR NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
set(_graphics_missing)
foreach(_tool clang ld.lld ninja git rustup)
  find_program(GRAPHICS_TOOL_${_tool} ${_tool} HINTS "$ENV{HOME}/.cargo/bin")
  if(NOT GRAPHICS_TOOL_${_tool})
    list(APPEND _graphics_missing ${_tool})
  endif()
endforeach()
if(GRAPHICS_TOOL_rustup)
  # The C library and its start code are those that Rust brings.
  execute_process(COMMAND "${GRAPHICS_TOOL_rustup}" target list --toolchain stable --installed
                  OUTPUT_VARIABLE _graphics_targets ERROR_QUIET)
  if(NOT _graphics_targets MATCHES "x86_64-unknown-linux-musl")
    list(APPEND _graphics_missing "rustup target add --toolchain stable x86_64-unknown-linux-musl")
  endif()
endif()
if(_graphics_missing)
  message(STATUS "The image will not contain the graphics service, missing: ${_graphics_missing}")
  return()
endif()
find_package(Python3 3.9 REQUIRED COMPONENTS Interpreter)
set(_graphics_out "${CMAKE_BINARY_DIR}/graphics-service")
set(_graphics_program "${SYSROOT_DIR}/System/bin/graphics-service")
file(GLOB _graphics_files CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/drivers/gpu/service/*")
add_custom_command(
  OUTPUT "${_graphics_program}"
  COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${GRAPHICS_TOOL_clang}" "PYTHONDONTWRITEBYTECODE=1"
          "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_graphics_service.py" "${_graphics_out}" --jobs ${ANYOS_HEAVY_JOBS}
  COMMAND ${CMAKE_COMMAND} -E copy "${_graphics_out}/graphics-service" "${_graphics_program}"
  COMMAND ${CMAKE_COMMAND} -E touch "${_graphics_program}"
  COMMAND ${CMAKE_COMMAND} -E copy_directory "${_graphics_out}/licenses" "${SYSROOT_DIR}/System/share/licenses/graphics-service"
  DEPENDS ${_graphics_files} "${CMAKE_SOURCE_DIR}/scripts/build_graphics_service.py" "${CMAKE_SOURCE_DIR}/scripts/build_mxe_mesa.py"
          "${CMAKE_SOURCE_DIR}/scripts/build_axe_lavapipe.py" "${CMAKE_SOURCE_DIR}/scripts/build_a64.py"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Building the graphics service")
list(APPEND DLL_BINS "${_graphics_program}")

# Linux programs reach it through this Vulkan library, see docs/lxe/vulkan.md.
foreach(_tool pkg-config dpkg-deb patch)
  find_program(GRAPHICS_TOOL_${_tool} ${_tool})
  if(NOT GRAPHICS_TOOL_${_tool})
    message(STATUS "Linux programs will not use the graphics service, missing: ${_tool}")
    return()
  endif()
endforeach()
set(_lxe_vulkan_out "${CMAKE_BINARY_DIR}/lxe-vulkan")
set(_lxe_vulkan "${SYSROOT_DIR}/System/share/lxe/vulkan/libvulkan_anyos.so")
file(GLOB _lxe_vulkan_files CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/scripts/lxe-mesa/*")
add_custom_command(
  OUTPUT "${_lxe_vulkan}"
  COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${GRAPHICS_TOOL_clang}" "PYTHONDONTWRITEBYTECODE=1"
          "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_lxe_vulkan.py" "${_lxe_vulkan_out}" --jobs ${ANYOS_HEAVY_JOBS}
  COMMAND ${CMAKE_COMMAND} -E copy "${_lxe_vulkan_out}/anyos.x86_64.json" "${SYSROOT_DIR}/System/share/lxe/vulkan/anyos.x86_64.json"
  COMMAND ${CMAKE_COMMAND} -E copy_directory "${_lxe_vulkan_out}/i386" "${SYSROOT_DIR}/System/share/lxe/vulkan/i386"
  COMMAND ${CMAKE_COMMAND} -E copy_directory "${_lxe_vulkan_out}/licenses" "${SYSROOT_DIR}/System/share/licenses/lxe-vulkan"
  COMMAND ${CMAKE_COMMAND} -E copy "${_lxe_vulkan_out}/libvulkan_anyos.so" "${_lxe_vulkan}"
  COMMAND ${CMAKE_COMMAND} -E touch "${_lxe_vulkan}"
  DEPENDS ${_lxe_vulkan_files} "${CMAKE_SOURCE_DIR}/scripts/build_lxe_vulkan.py" "${CMAKE_SOURCE_DIR}/scripts/build_axe_lavapipe.py"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Building the Vulkan library of Linux programs")
list(APPEND DLL_BINS "${_lxe_vulkan}")

# The same driver for native programs, see docs/graphics-api.md#native-programs.
set(_native_vulkan_out "${CMAKE_BINARY_DIR}/native-vulkan")
set(_native_vulkan "${SYSROOT_DIR}/Libraries/libvulkan.so")
file(GLOB _native_vulkan_files CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/libs/libvulkan/*" "${CMAKE_SOURCE_DIR}/libs/libc64/src/*.c")
add_custom_command(
  OUTPUT "${_native_vulkan}"
  COMMAND ${CMAKE_COMMAND} -E env "MXE_CLANG=${GRAPHICS_TOOL_clang}" "PYTHONDONTWRITEBYTECODE=1"
          "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_native_vulkan.py" "${_native_vulkan_out}" --jobs ${ANYOS_HEAVY_JOBS}
  COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/Libraries" "${SYSROOT_DIR}/System/share/licenses/libvulkan"
  COMMAND ${CMAKE_COMMAND} -E copy "${_native_vulkan_out}/mesa.txt" "${SYSROOT_DIR}/System/share/licenses/libvulkan/mesa.txt"
  COMMAND ${CMAKE_COMMAND} -E copy "${_native_vulkan_out}/libvulkan.so" "${_native_vulkan}"
  COMMAND ${CMAKE_COMMAND} -E touch "${_native_vulkan}"
  DEPENDS ${_lxe_vulkan_files} ${_native_vulkan_files} "${CMAKE_SOURCE_DIR}/scripts/build_native_vulkan.py"
          "${CMAKE_SOURCE_DIR}/scripts/build_lxe_vulkan.py" "${CMAKE_SOURCE_DIR}/scripts/build_axe_lavapipe.py"
          "${CMAKE_SOURCE_DIR}/libs/libvideo/provider.ld"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Building the Vulkan library of native programs")
list(APPEND DLL_BINS "${_native_vulkan}")
