# AMD's open graphics driver as a module, with AMD's firmware for Radeon cards
# since 2016. Nothing loads it unless the start menu asks for it. Finished
# builds are kept in the user's cache.
if(NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
option(ANYOS_AMDGPU "Include AMD's graphics driver and firmware" ON)
set(_amdgpu "${CMAKE_SOURCE_DIR}/scripts/stage_amdgpu.py")
if(NOT ANYOS_AMDGPU)
  execute_process(COMMAND ${PYTHON_EXECUTABLE} "${_amdgpu}" --remove "${SYSROOT_DIR}")
  return()
endif()
execute_process(COMMAND ${PYTHON_EXECUTABLE} "${_amdgpu}" --check
  RESULT_VARIABLE _amdgpu_missing ERROR_VARIABLE _amdgpu_reason ERROR_STRIP_TRAILING_WHITESPACE)
if(_amdgpu_missing)
  message(WARNING "The image will not contain AMD's graphics driver: ${_amdgpu_reason}")
  return()
endif()
file(GLOB_RECURSE _amdgpu_sources CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/drivers/linuxkpi/*" "${CMAKE_SOURCE_DIR}/drivers/gpu/linux/*"
  "${CMAKE_SOURCE_DIR}/drivers/gpu/amd/linux/*" "${CMAKE_SOURCE_DIR}/drivers/module/include/*")
# Only written when the driver is there. Without a network the build warns,
# goes on without the driver and tries again next time.
set(_amdgpu_stamp "${CMAKE_BINARY_DIR}/amdgpu.stamp")
add_custom_command(
  OUTPUT "${_amdgpu_stamp}"
  COMMAND ${PYTHON_EXECUTABLE} "${_amdgpu}" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/amdgpu" "${_amdgpu_stamp}"
  DEPENDS "${SYSROOT_DIR}/.stamp" "${_amdgpu}" "${CMAKE_SOURCE_DIR}/scripts/build_drm_module.py" ${_amdgpu_sources}
  VERBATIM
  COMMENT "Staging AMD's graphics driver and firmware")
list(APPEND NETWORK_FIRMWARE "${_amdgpu_stamp}")
