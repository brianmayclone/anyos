# Direct3D 11 for 32-bit Windows programs. DXVK translates it to Vulkan, which
# comes from the interface of anyOS (docs/graphics-api.md): the virtual card or
# the graphics service does the work, so no LLVM is needed here.
if(NOT ANYOS_ARCH STREQUAL "x86_64" OR NOT ANYOS_WXE_D3D11)
  return()
endif()
set(_d3d11_src "${CMAKE_SOURCE_DIR}/scripts/wxe-mesa")
execute_process(COMMAND bash "${_d3d11_src}/stage-d3d11-32.sh" --check
  RESULT_VARIABLE _d3d11_missing ERROR_VARIABLE _d3d11_reason ERROR_STRIP_TRAILING_WHITESPACE)
if(_d3d11_missing)
  message(WARNING "The image will not contain the Direct3D 11 provider for 32-bit programs: ${_d3d11_reason}")
  return()
endif()
set(_d3d11_files32
  "${SYSROOT_DIR}/System/share/wxe/d3d11_32.dll"
  "${SYSROOT_DIR}/System/share/wxe/dxgi_32.dll"
  "${SYSROOT_DIR}/System/share/wxe/vulkan_32.dll"
  "${SYSROOT_DIR}/System/share/wxe/d3d11_32.id"
  "${SYSROOT_DIR}/System/share/licenses/dxvk/LICENSE-32"
  "${SYSROOT_DIR}/System/share/licenses/mesa/venus32.rst")
add_custom_command(
  OUTPUT ${_d3d11_files32}
  COMMAND ${CMAKE_COMMAND} -E env "JOBS=${ANYOS_HEAVY_JOBS}" bash "${_d3d11_src}/stage-d3d11-32.sh" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/wxe-d3d11-32"
  DEPENDS "${_d3d11_src}/stage-d3d11-32.sh" "${_d3d11_src}/build-d3d11-32.sh" "${_d3d11_src}/build-d3d11.sh"
      "${_d3d11_src}/build-venus.sh" "${_d3d11_src}/mingw32.ini" "${_d3d11_src}/venus.patch" "${_d3d11_src}/venus.json"
      "${_d3d11_src}/vn_renderer_wxe.c" "${_d3d11_src}/wxe_memory.h" "${_d3d11_src}/wxe_semaphore.h"
      "${_d3d11_src}/dxvk.patch" "${_d3d11_src}/dxvk-memory.patch"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Staging the Direct3D 11 provider for 32-bit programs in WXE")
list(APPEND DLL_BINS ${_d3d11_files32})
