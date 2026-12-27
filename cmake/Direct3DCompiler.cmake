# D3DCompiler_47.dll for Windows programs that compile their shaders themselves.
# It is the compiler of vkd3d, built from the pinned sources in scripts/wxe-mesa.
# Finished builds are kept in the user's cache.
if(NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
option(ANYOS_WXE_D3DCOMPILER "Include the shader compiler of Direct3D for WXE" ON)
if(NOT ANYOS_WXE_D3DCOMPILER)
  return()
endif()
set(_d3dcompiler_src "${CMAKE_SOURCE_DIR}/scripts/wxe-mesa")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/scripts/prebuilt.tsv")
execute_process(COMMAND bash "${_d3dcompiler_src}/stage-d3dcompiler.sh" --check
  RESULT_VARIABLE _d3dcompiler_missing ERROR_VARIABLE _d3dcompiler_reason ERROR_STRIP_TRAILING_WHITESPACE)
if(_d3dcompiler_missing)
  message(WARNING "The image will not contain the shader compiler of Direct3D: ${_d3dcompiler_reason}")
  return()
endif()
set(_d3dcompiler_files
  "${SYSROOT_DIR}/System/share/wxe/d3dcompiler_47.dll"
  "${SYSROOT_DIR}/System/share/wxe/d3dcompiler_47_32.dll"
  "${SYSROOT_DIR}/System/share/wxe/d3dcompiler.id"
  "${SYSROOT_DIR}/System/share/licenses/vkd3d/LICENSE")
add_custom_command(
  OUTPUT ${_d3dcompiler_files}
  COMMAND bash "${_d3dcompiler_src}/stage-d3dcompiler.sh" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/wxe-d3dcompiler"
  DEPENDS "${_d3dcompiler_src}/stage-d3dcompiler.sh" "${_d3dcompiler_src}/build-d3dcompiler.sh"
      "${_d3dcompiler_src}/d3dcompiler.c" "${_d3dcompiler_src}/d3dcompiler.def"
      "${_d3dcompiler_src}/d3dcompiler.rc" "${_d3dcompiler_src}/mingw-names.sh"
      "${_d3dcompiler_src}/place_dll.py"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Staging the shader compiler of Direct3D for WXE")
list(APPEND DLL_BINS ${_d3dcompiler_files})
