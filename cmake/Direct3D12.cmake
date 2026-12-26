# Direct3D 12 for 64-bit Windows programs. vkd3d-proton translates it to Vulkan,
# which comes with the Direct3D 11 provider. It is compiled from the pinned sources
# in scripts/wxe-mesa. Finished builds are kept in the user's cache.
if(NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
option(ANYOS_WXE_D3D12 "Include the Direct3D 12 provider for WXE" ON)
if(NOT ANYOS_WXE_D3D12)
  return()
endif()
set(_d3d12_src "${CMAKE_SOURCE_DIR}/scripts/wxe-mesa")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/scripts/prebuilt.tsv")
execute_process(COMMAND bash "${_d3d12_src}/stage-d3d12.sh" --check
  RESULT_VARIABLE _d3d12_missing ERROR_VARIABLE _d3d12_reason ERROR_STRIP_TRAILING_WHITESPACE)
if(_d3d12_missing)
  message(WARNING "The image will not contain the Direct3D 12 provider: ${_d3d12_reason}")
  return()
endif()
set(_d3d12_files
  "${SYSROOT_DIR}/System/share/wxe/d3d12.dll"
  "${SYSROOT_DIR}/System/share/wxe/d3d12core.dll"
  "${SYSROOT_DIR}/System/share/wxe/d3d12.id"
  "${SYSROOT_DIR}/System/share/licenses/vkd3d-proton/LICENSE"
  "${SYSROOT_DIR}/System/share/licenses/dxil-spirv/LICENSE.MIT"
  "${SYSROOT_DIR}/System/share/licenses/dxbc-spirv/LICENSE")
add_custom_command(
  OUTPUT ${_d3d12_files}
  COMMAND ${CMAKE_COMMAND} -E env "JOBS=${ANYOS_HEAVY_JOBS}" bash "${_d3d12_src}/stage-d3d12.sh" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/wxe-d3d12"
  DEPENDS "${_d3d12_src}/stage-d3d12.sh" "${_d3d12_src}/place_dll.py" "${_d3d12_src}/build-d3d12.sh" "${_d3d12_src}/mingw64.ini"
      "${_d3d12_src}/vkd3d.patch" "${_d3d12_src}/mingw-names.sh"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Staging the Direct3D 12 provider for WXE")
list(APPEND DLL_BINS ${_d3d12_files})
