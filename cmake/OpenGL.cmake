# OpenGL for 64-bit Windows programs. Mesa draws on VirGL, or on the processor
# without a graphics card for the guest. It is compiled from the pinned source in
# scripts/wxe-mesa. Finished builds are kept in the user's cache.
if(NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
option(ANYOS_WXE_OPENGL "Include the OpenGL provider for WXE" ON)
if(NOT ANYOS_WXE_OPENGL)
  return()
endif()
set(_opengl_src "${CMAKE_SOURCE_DIR}/scripts/wxe-mesa")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/scripts/prebuilt.tsv")
execute_process(COMMAND bash "${_opengl_src}/stage-opengl.sh" --check
  RESULT_VARIABLE _opengl_missing ERROR_VARIABLE _opengl_reason ERROR_STRIP_TRAILING_WHITESPACE)
if(_opengl_missing)
  message(WARNING "The image will not contain the OpenGL provider: ${_opengl_reason}")
  return()
endif()
set(_opengl_files
  "${SYSROOT_DIR}/System/share/wxe/opengl32.dll"
  "${SYSROOT_DIR}/System/share/wxe/wxe_gallium_wgl.dll"
  "${SYSROOT_DIR}/System/share/wxe/opengl.id"
  "${SYSROOT_DIR}/System/share/licenses/mesa/opengl.rst")
add_custom_command(
  OUTPUT ${_opengl_files}
  COMMAND ${CMAKE_COMMAND} -E env "JOBS=${ANYOS_HEAVY_JOBS}" bash "${_opengl_src}/stage-opengl.sh" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/wxe-opengl"
  DEPENDS "${_opengl_src}/stage-opengl.sh" "${_opengl_src}/place_dll.py" "${_opengl_src}/build.sh" "${_opengl_src}/mingw64.ini"
      "${_opengl_src}/virpipe.patch" "${_opengl_src}/wxe_pipe.h" "${_opengl_src}/mingw-names.sh"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Staging the OpenGL provider for WXE")
list(APPEND DLL_BINS ${_opengl_files})
