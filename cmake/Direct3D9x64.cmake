# Direct3D 9 for 64-bit Windows programs with a graphics card. DXVK translates it to
# Vulkan and uses the driver for the card that comes with Direct3D11.cmake.
if(NOT ANYOS_ARCH STREQUAL "x86_64" OR NOT ANYOS_WXE_D3D11)
  return()
endif()
set(_d3d9_src "${CMAKE_SOURCE_DIR}/scripts/wxe-mesa")
execute_process(COMMAND bash "${_d3d9_src}/stage-d3d9-64.sh" --check
  RESULT_VARIABLE _d3d9_missing ERROR_VARIABLE _d3d9_reason ERROR_STRIP_TRAILING_WHITESPACE)
if(_d3d9_missing)
  message(WARNING "The image will not contain the Direct3D 9 provider for 64-bit programs: ${_d3d9_reason}")
  return()
endif()
set(_d3d9_files64
  "${SYSROOT_DIR}/System/share/wxe/d3d9_64.dll"
  "${SYSROOT_DIR}/System/share/wxe/d3d9_64.id"
  "${SYSROOT_DIR}/System/share/licenses/dxvk/LICENSE-d3d9")
add_custom_command(
  OUTPUT ${_d3d9_files64}
  COMMAND ${CMAKE_COMMAND} -E env "JOBS=${ANYOS_HEAVY_JOBS}" bash "${_d3d9_src}/stage-d3d9-64.sh" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/wxe-d3d9-64"
  DEPENDS "${_d3d9_src}/stage-d3d9-64.sh" "${_d3d9_src}/build-d3d9-64.sh" "${_d3d9_src}/build-d3d11.sh"
      "${_d3d9_src}/mingw64.ini" "${_d3d9_src}/dxvk.patch"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Staging the Direct3D 9 provider for 64-bit programs in WXE")
list(APPEND DLL_BINS ${_d3d9_files64})
