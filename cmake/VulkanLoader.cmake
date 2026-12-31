# vulkan-1.dll for Windows programs that use Vulkan themselves. It is the loader of
# Khronos, built from the pinned sources in scripts/wxe-mesa, and leads to the
# drivers of Direct3D 11. Finished builds are kept in the user's cache.
if(NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
option(ANYOS_WXE_VULKAN_LOADER "Include the Vulkan loader for WXE" ON)
if(NOT ANYOS_WXE_VULKAN_LOADER)
  return()
endif()
set(_vkloader_src "${CMAKE_SOURCE_DIR}/scripts/wxe-mesa")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/scripts/prebuilt.tsv")
execute_process(COMMAND bash "${_vkloader_src}/stage-vulkan-loader.sh" --check
  RESULT_VARIABLE _vkloader_missing ERROR_VARIABLE _vkloader_reason ERROR_STRIP_TRAILING_WHITESPACE)
if(_vkloader_missing)
  message(WARNING "The image will not contain the Vulkan loader: ${_vkloader_reason}")
  return()
endif()
set(_vkloader_files
  "${SYSROOT_DIR}/System/share/wxe/vulkan_loader.dll"
  "${SYSROOT_DIR}/System/share/wxe/vulkan_loader_32.dll"
  "${SYSROOT_DIR}/System/share/wxe/wxe-vulkan.json"
  "${SYSROOT_DIR}/System/share/wxe/wxe-vulkan-card.json"
  "${SYSROOT_DIR}/System/share/wxe/vulkan_loader.id"
  "${SYSROOT_DIR}/System/share/licenses/vulkan-loader/LICENSE")
add_custom_command(
  OUTPUT ${_vkloader_files}
  COMMAND bash "${_vkloader_src}/stage-vulkan-loader.sh" "${SYSROOT_DIR}" "${CMAKE_BINARY_DIR}/wxe-vulkan-loader"
  DEPENDS "${_vkloader_src}/stage-vulkan-loader.sh" "${_vkloader_src}/build-vulkan-loader.sh"
      "${_vkloader_src}/mingw-names.sh" "${_vkloader_src}/place_dll.py"
  JOB_POOL heavy
  VERBATIM
  COMMENT "Staging the Vulkan loader for WXE")
list(APPEND DLL_BINS ${_vkloader_files})
