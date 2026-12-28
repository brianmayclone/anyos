# Direct3D 11 for 64-bit Windows programs. DXVK translates it to Vulkan, and
# Mesa's lavapipe runs Vulkan on the processor. Both are compiled from the
# pinned sources in scripts/wxe-mesa. With a graphics card, a second Vulkan driver
# hands the work to the card through the interface of anyOS. Finished builds are kept in the user's
# cache, because the first one also compiles LLVM.
if(NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
option(ANYOS_WXE_D3D11 "Include the Direct3D 11 provider for WXE" ON)
if(NOT ANYOS_WXE_D3D11)
  return()
endif()
set(_d3d11_src "${CMAKE_SOURCE_DIR}/scripts/wxe-mesa")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/scripts/prebuilt.tsv")
execute_process(COMMAND bash "${_d3d11_src}/stage-d3d11.sh" --check
  RESULT_VARIABLE _d3d11_missing ERROR_VARIABLE _d3d11_reason ERROR_STRIP_TRAILING_WHITESPACE)
if(_d3d11_missing)
  message(WARNING "The image will not contain the Direct3D 11 provider: ${_d3d11_reason}")
  return()
endif()
set(_d3d11_files
  "${SYSROOT_DIR}/System/share/wxe/d3d11.dll"
  "${SYSROOT_DIR}/System/share/wxe/vulkan.dll"
  "${SYSROOT_DIR}/System/share/wxe/vulkan_card.dll"
  "${SYSROOT_DIR}/System/share/wxe/d3d11.id"
  "${SYSROOT_DIR}/System/share/licenses/dxvk/LICENSE"
  "${SYSROOT_DIR}/System/share/licenses/mesa/lavapipe.rst"
  "${SYSROOT_DIR}/System/share/licenses/llvm/LICENSE.TXT")
add_custom_command(
  OUTPUT ${_d3d11_files}
  COMMAND ${CMAKE_COMMAND} -E env "JOBS=${ANYOS_HEAVY_JOBS}" bash "${_d3d11_src}/stage-d3d11.sh" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/wxe-d3d11"
  DEPENDS "${_d3d11_src}/stage-d3d11.sh" "${_d3d11_src}/place_dll.py" "${_d3d11_src}/build-d3d11.sh" "${_d3d11_src}/mingw64.ini"
      "${_d3d11_src}/dxvk.patch" "${_d3d11_src}/lavapipe.patch" "${_d3d11_src}/llvm-config.sh" "${_d3d11_src}/disk_cache_windows.c"
      "${_d3d11_src}/build-venus.sh" "${_d3d11_src}/venus.patch" "${_d3d11_src}/venus.json" "${_d3d11_src}/vn_renderer_wxe.c"
      "${_d3d11_src}/wxe_memory.h" "${_d3d11_src}/wxe_semaphore.h"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Staging the Direct3D 11 provider for WXE")
list(APPEND DLL_BINS ${_d3d11_files})
