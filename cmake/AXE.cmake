# Stage a real x86-64 Android userspace. Keep input archives, host tools,
# downloaded applications and test fixtures out of the system image.
option(ANYOS_AXE_RUNTIME "Include the Android 14 AXE runtime" ON)
set(AXE_DEST "${SYSROOT_DIR}/System/axe")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${AXE_SOURCE}/runtime.files")
file(STRINGS "${AXE_SOURCE}/runtime.files" AXE_MANIFEST)
if(ANYOS_AXE_RUNTIME)
  find_package(Python3 3.11 REQUIRED COMPONENTS Interpreter)
  find_program(AXE_DEBUGFS debugfs HINTS /usr/sbin /sbin REQUIRED)
  find_program(AXE_CURL curl REQUIRED)
  get_filename_component(AXE_DEBUGFS_DIR "${AXE_DEBUGFS}" DIRECTORY)
  set(AXE_BUILD_SCRIPT "${CMAKE_SOURCE_DIR}/scripts/build_axe.py")
  set(AXE_FILES "${AXE_DEST}/SHA256SUMS")
  foreach(AXE_ENTRY IN LISTS AXE_MANIFEST)
    list(APPEND AXE_FILES "${AXE_DEST}/${AXE_ENTRY}")
  endforeach()
  file(GLOB AXE_HEADERS CONFIGURE_DEPENDS "${AXE_SOURCE}/*.h")
  file(GLOB_RECURSE AXE_RENDERER CONFIGURE_DEPENDS
       "${CMAKE_SOURCE_DIR}/libs/libgl/src/*.rs"
       "${CMAKE_SOURCE_DIR}/libs/libgpu/src/*.rs"
       "${CMAKE_SOURCE_DIR}/libs/libgpu_abi/src/*.rs"
       "${CMAKE_SOURCE_DIR}/libs/libsyscall/src/*.rs")
  add_custom_command(
    OUTPUT ${AXE_FILES}
    COMMAND ${CMAKE_COMMAND} -E env
            "PATH=${AXE_DEBUGFS_DIR}:$ENV{PATH}" PYTHONDONTWRITEBYTECODE=1
            "${Python3_EXECUTABLE}" "${AXE_BUILD_SCRIPT}" "${AXE_DEST}"
    DEPENDS "${AXE_SOURCE}/media.c" "${AXE_SOURCE}/egl.c" "${CMAKE_SOURCE_DIR}/libs/libgl/Cargo.toml"
            "${CMAKE_SOURCE_DIR}/libs/libgl/Cargo.lock" ${AXE_RENDERER}
            "${AXE_BUILD_SCRIPT}" "${AXE_SOURCE}/art.py" "${AXE_SOURCE}/art-probe.c"
            "${AXE_SOURCE}/LocalRegistry.java" "${AXE_SOURCE}/SessionKeys.java" "${AXE_SOURCE}/hwui.sha256"
            "${AXE_SOURCE}/NOTICE.md" "${AXE_SOURCE}/runtime.files" ${AXE_HEADERS}
    COMMENT "Staging the verified Android 14 userspace and license notices for AXE"
    VERBATIM
  )
  list(APPEND RUST_USER_BINS ${AXE_FILES})
elseif(EXISTS "${AXE_DEST}/SHA256SUMS")
  # Reconfiguring the same build tree must also disable the staged runtime.
  # Preserve Orbit, NativeActivity and any independently installed packages.
  foreach(AXE_ENTRY IN LISTS AXE_MANIFEST)
    file(REMOVE "${AXE_DEST}/${AXE_ENTRY}")
  endforeach()
  file(REMOVE "${AXE_DEST}/SHA256SUMS")
endif()
