# The graphics service for Vulkan drivers that are made for Windows, see
# docs/graphics-api.md. It only runs when a Windows graphics driver does.
if(NOT ANYOS_GRAPHICS_SERVICE OR NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
find_program(MINGW_X64_CC NAMES x86_64-w64-mingw32-gcc-posix x86_64-w64-mingw32-gcc)
if(NOT MINGW_X64_CC AND NOT DEFINED ENV{MINGW_CC})
  message(STATUS "The image will not contain the graphics service for Windows drivers, missing: gcc-mingw-w64-x86-64-posix")
  return()
endif()
find_package(Python3 3.9 REQUIRED COMPONENTS Interpreter)
set(_graphics_out "${CMAKE_BINARY_DIR}/graphics-service-windows")
set(_graphics_program "${SYSROOT_DIR}/System/bin/graphics-service.exe")
file(GLOB_RECURSE _graphics_files CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/drivers/gpu/service-windows/*")
add_custom_command(
  OUTPUT "${_graphics_program}"
  COMMAND ${CMAKE_COMMAND} -E env "PYTHONDONTWRITEBYTECODE=1"
          "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_windows_graphics_service.py" "${_graphics_out}" --jobs ${ANYOS_HEAVY_JOBS}
  COMMAND ${CMAKE_COMMAND} -E copy "${_graphics_out}/graphics-service.exe" "${_graphics_program}"
  COMMAND ${CMAKE_COMMAND} -E touch "${_graphics_program}"
  COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/System/share/licenses/graphics-service"
  COMMAND ${CMAKE_COMMAND} -E copy "${_graphics_out}/virglrenderer.txt" "${SYSROOT_DIR}/System/share/licenses/graphics-service/virglrenderer-windows.txt"
  DEPENDS ${_graphics_files} "${CMAKE_SOURCE_DIR}/drivers/gpu/service/virglrenderer.patch"
          "${CMAKE_SOURCE_DIR}/scripts/build_windows_graphics_service.py" "${CMAKE_SOURCE_DIR}/scripts/build_graphics_service.py"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Building the graphics service for Windows drivers")
list(APPEND DLL_BINS "${_graphics_program}")
