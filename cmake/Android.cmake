# Android 14 for AXE: the tree is put together in the build folder and packed.
# anyOS unpacks it once after an installation or update, see bin/axe/src/unpack.rs.
option(ANYOS_AXE_RUNTIME "Include Android 14 for AXE" ON)
set(AXE_PACKED "${SYSROOT_DIR}/System/share/axe")
set(AXE_LICENSES "${SYSROOT_DIR}/System/share/licenses/android")
if(ANYOS_AXE_RUNTIME AND ANYOS_ARCH STREQUAL "x86_64" AND CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux")
  find_package(Python3 3.11 REQUIRED COMPONENTS Interpreter)
  find_program(AXE_CLANG clang REQUIRED)
  find_program(AXE_LLD ld.lld REQUIRED)
  set(AXE_TREE "${CMAKE_BINARY_DIR}/axe-tree")
  file(GLOB_RECURSE AXE_SOURCES CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/bin/axe/runtime/*" "${CMAKE_SOURCE_DIR}/bin/axe/orbit/*"
       "${CMAKE_SOURCE_DIR}/libs/liba64/*" "${CMAKE_SOURCE_DIR}/scripts/android/*")
  add_custom_command(
    OUTPUT "${AXE_PACKED}/android.list"
    COMMAND ${CMAKE_COMMAND} -E env PYTHONDONTWRITEBYTECODE=1
            "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/build_axe_tree.py" "${AXE_TREE}" --jobs ${ANYOS_HEAVY_JOBS}
    COMMAND ${CMAKE_COMMAND} -E env PYTHONDONTWRITEBYTECODE=1
            "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/scripts/pack_android.py" "${AXE_TREE}" "${AXE_PACKED}" --jobs ${ANYOS_HEAVY_JOBS}
    COMMAND ${CMAKE_COMMAND} -E rm -rf "${AXE_LICENSES}"
    COMMAND ${CMAKE_COMMAND} -E copy_directory "${AXE_TREE}/licenses" "${AXE_LICENSES}"
    DEPENDS scripts/build_axe_tree.py scripts/build_android.py scripts/build_android_kit.py scripts/build_a64.py scripts/build_axe.py scripts/build_axe_lavapipe.py
            scripts/android_licenses.py scripts/android_private.py scripts/check_private.py
            scripts/build_axe_services.py scripts/axe_start_image.py scripts/pack_android.py scripts/prebuilt.tsv ${AXE_SOURCES}
    COMMENT "Building and packing Android 14 for AXE"
    JOB_POOL heavy
    VERBATIM
  )
  list(APPEND RUST_USER_BINS "${AXE_PACKED}/android.list")
else()
  file(REMOVE_RECURSE "${AXE_PACKED}" "${AXE_LICENSES}")
endif()
# Earlier versions put the files of Android into the image one by one.
file(REMOVE_RECURSE "${SYSROOT_DIR}/System/axe/system" "${SYSROOT_DIR}/System/axe/licenses" "${SYSROOT_DIR}/System/var/lxe/rootfs/opt/axe")
file(REMOVE "${SYSROOT_DIR}/System/axe/SHA256SUMS" "${CMAKE_BINARY_DIR}/axe-tree.stamp")
