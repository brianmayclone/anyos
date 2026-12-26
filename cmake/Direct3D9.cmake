# Direct3D 9 for 32-bit Windows programs on VirGL. The provider is Mesa's
# Gallium Nine, compiled from the pinned source in scripts/wxe-mesa. Finished
# builds are kept in the user's cache, because most builds start from scratch.
if(NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
option(ANYOS_WXE_D3D9 "Include the Direct3D 9 provider for WXE" ON)
if(NOT ANYOS_WXE_D3D9)
  return()
endif()
set(_nine_src "${CMAKE_SOURCE_DIR}/scripts/wxe-mesa")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/scripts/prebuilt.tsv")
execute_process(COMMAND bash "${_nine_src}/stage-nine.sh" --check
  RESULT_VARIABLE _nine_missing ERROR_VARIABLE _nine_reason ERROR_STRIP_TRAILING_WHITESPACE)
if(_nine_missing)
  message(WARNING "The image will not contain the Direct3D 9 provider: ${_nine_reason}")
  return()
endif()
set(_nine_files
  "${SYSROOT_DIR}/System/share/wxe/d3d9.dll"
  "${SYSROOT_DIR}/System/share/wxe/d3d9.id"
  "${SYSROOT_DIR}/System/share/licenses/mesa/license.rst")
add_custom_command(
  OUTPUT ${_nine_files}
  COMMAND ${CMAKE_COMMAND} -E env "JOBS=${ANYOS_HEAVY_JOBS}" bash "${_nine_src}/stage-nine.sh" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/wxe-nine32"
  DEPENDS "${_nine_src}/stage-nine.sh" "${_nine_src}/build-nine.sh" "${_nine_src}/mingw32.ini"
      "${_nine_src}/virpipe.patch" "${_nine_src}/nine.patch" "${_nine_src}/wxe_d3d9.c"
      "${_nine_src}/wxe_present.h" "${_nine_src}/wxe_pipe.h"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Staging the Direct3D 9 provider for WXE")
list(APPEND DLL_BINS ${_nine_files})
