# The native player uses the user-space loader even in builds without any
# installed codec packages. Keep decoder objects out of Cargo and the kernel.
if(NOT ANYOS_ARCH STREQUAL "x86_64")
  return()
endif()
option(ANYOS_VIDEO_FFMPEG "Build the external FFmpeg video provider" ON)
if(NOT ANYOS_VIDEO_FFMPEG)
  return()
endif()
set(_video_src "${CMAKE_SOURCE_DIR}/libs/libvideo")
set(_video_vendor "${CMAKE_SOURCE_DIR}/third_party/ffmpeg")
set(_video_dir "${CMAKE_BINARY_DIR}/video")
set(ANYOS_VIDEO_AOM_ARCHIVE "" CACHE FILEPATH "Optional local aom_3.14.1.orig.tar.xz for AV1 decoding")
set(_video_extra "")
set(_video_options "")
if(ANYOS_VIDEO_AOM_ARCHIVE)
  set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${ANYOS_VIDEO_AOM_ARCHIVE}")
  file(SHA256 "${ANYOS_VIDEO_AOM_ARCHIVE}" _video_aom_sha)
  if(NOT _video_aom_sha STREQUAL "4ef9882eda023582499511b845f4d4368a34c9886f545a7eea4ca20799d3c161")
    message(FATAL_ERROR "Unexpected aom_3.14.1.orig.tar.xz checksum")
  endif()
  find_program(_video_pkgconfig pkg-config REQUIRED)
  # Separate configuration, objects and install tree from the default build.
  set(_video_dir "${_video_dir}/av1")
  set(_video_options av1)
  set(_video_extra "${_video_dir}/.aom")
  file(MAKE_DIRECTORY "${_video_dir}/aom-src")
  add_custom_command(
    OUTPUT "${_video_extra}"
    COMMAND ${CMAKE_COMMAND} -E tar xf "${ANYOS_VIDEO_AOM_ARCHIVE}"
    COMMAND sh "${_video_src}/build-av1.sh" "${_video_dir}/aom-src" "${_video_dir}"
    COMMAND ${CMAKE_COMMAND} -E touch "${_video_extra}"
    WORKING_DIRECTORY "${_video_dir}/aom-src"
    DEPENDS "${ANYOS_VIDEO_AOM_ARCHIVE}" "${_video_src}/build-av1.sh"
    VERBATIM
    COMMENT "Building optional offline AV1 decoder")
  foreach(_notice LICENSE PATENTS)
    set(_dest "${SYSROOT_DIR}/System/share/licenses/aom/${_notice}")
    add_custom_command(OUTPUT "${_dest}"
      COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/System/share/licenses/aom"
      COMMAND ${CMAKE_COMMAND} -E copy "${_video_dir}/aom-src/${_notice}" "${_dest}"
      DEPENDS "${_video_extra}")
    list(APPEND DLL_BINS "${_dest}")
  endforeach()
endif()
set(_video_archive "${_video_vendor}/ffmpeg-8.1.4.tar.xz")
set(_video_unpack "${_video_dir}/ffmpeg-8.1.4")
set(_video_provider "${SYSROOT_DIR}/Libraries/Codecs/ffmpeg.so")
set(_video_license "${SYSROOT_DIR}/System/share/licenses/ffmpeg/COPYING.LGPLv2.1")
file(SHA256 "${_video_archive}" _video_sha)
if(NOT _video_sha STREQUAL "8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac")
  message(FATAL_ERROR "Unexpected FFmpeg source archive checksum")
endif()
file(MAKE_DIRECTORY "${_video_dir}/objects")
add_custom_command(
  OUTPUT "${_video_dir}/.archives"
  COMMAND ${CMAKE_COMMAND} -E tar xf "${_video_archive}"
  COMMAND sh "${_video_src}/build-codecs.sh" "${_video_unpack}" "${_video_dir}/objects" ${_video_options}
  COMMAND ${CMAKE_COMMAND} -E touch "${_video_dir}/.archives"
  DEPENDS ${_video_extra} "${_video_archive}" "${_video_src}/build-codecs.sh"
  WORKING_DIRECTORY "${_video_dir}"
  COMMENT "Building offline FFmpeg decoder libraries for the external provider")
file(GLOB_RECURSE _video_libc CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/libs/libc64/src/*" "${CMAKE_SOURCE_DIR}/libs/libc64/include/*")
add_custom_command(
  OUTPUT "${_video_provider}" "${_video_license}"
  COMMAND sh "${_video_src}/link.sh" "${_video_unpack}" "${_video_src}" "${_video_dir}/objects" ${_video_options}
  COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/Libraries/Codecs"
      "${SYSROOT_DIR}/System/share/licenses/ffmpeg"
  COMMAND ${CMAKE_COMMAND} -E copy "${_video_dir}/objects/ffmpeg.so" "${_video_provider}"
  COMMAND ${CMAKE_COMMAND} -E copy "${_video_vendor}/COPYING.LGPLv2.1" "${_video_license}"
  DEPENDS "${_video_dir}/.archives" ${_video_libc}
      "${_video_src}/codec.h" "${_video_src}/ffmpeg.c" "${_video_src}/runtime.c"
      "${_video_src}/provider.ld" "${_video_src}/provider.map" "${_video_src}/link.sh"
      "${_video_vendor}/COPYING.LGPLv2.1"
  COMMENT "Linking loadable video provider ffmpeg.so")
list(APPEND DLL_BINS "${_video_provider}" "${_video_license}")
