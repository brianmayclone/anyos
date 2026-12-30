# OpenGL for 32-bit and 64-bit Windows programs. Mesa draws on VirGL, or on the processor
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
# Detect each toolchain independently. A missing cross compiler must not
# disable an available provider of the other width.
foreach(_bits IN ITEMS 64 32)
  set(_suffix "")
  if(_bits EQUAL 32)
    set(_suffix "_32")
  endif()
  execute_process(COMMAND ${CMAKE_COMMAND} -E env "WXE_WGL_BITS=${_bits}" bash "${_opengl_src}/stage-opengl.sh" --check
    RESULT_VARIABLE _opengl_missing ERROR_VARIABLE _opengl_reason ERROR_STRIP_TRAILING_WHITESPACE)
  if(_opengl_missing)
    message(WARNING "The image will not contain the ${_bits}-bit OpenGL provider: ${_opengl_reason}")
    continue()
  endif()
  set(_opengl_files
    "${SYSROOT_DIR}/System/share/wxe/opengl32${_suffix}.dll"
    "${SYSROOT_DIR}/System/share/wxe/wxe_gallium_wgl${_suffix}.dll"
    "${SYSROOT_DIR}/System/share/wxe/opengl${_suffix}.id"
    "${SYSROOT_DIR}/System/share/licenses/mesa/opengl${_suffix}.rst")
  add_custom_command(
    OUTPUT ${_opengl_files}
    COMMAND ${CMAKE_COMMAND} -E env "WXE_WGL_BITS=${_bits}" "JOBS=${ANYOS_HEAVY_JOBS}" bash "${_opengl_src}/stage-opengl.sh" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/wxe-opengl${_suffix}"
    DEPENDS "${_opengl_src}/stage-opengl.sh" "${_opengl_src}/place_dll.py" "${_opengl_src}/build.sh" "${_opengl_src}/mingw${_bits}.ini"
        "${_opengl_src}/virpipe.patch" "${_opengl_src}/wxe_pipe.h" "${_opengl_src}/mingw-names.sh"
    JOB_POOL heavy
    VERBATIM
    COMMENT "Staging the ${_bits}-bit OpenGL provider for WXE")
  list(APPEND DLL_BINS ${_opengl_files})
endforeach()
