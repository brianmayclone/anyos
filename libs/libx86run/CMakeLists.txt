# Builds the translator from the parts that scripts/build_x86run.py unpacked.
cmake_minimum_required(VERSION 3.20)
project(x86run LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
set(CMAKE_VISIBILITY_INLINES_HIDDEN ON)
set(BUILD_SHARED_LIBS OFF)
set(BUILD_TESTING OFF)

# What the build of the whole project would set for its parts.
set(ARCHITECTURE_arm64 1)
set(BUILD_STEAM_SUPPORT ON) # installs nothing
set(FEX_TUNE_COMPILE_FLAGS -march=armv8-a+crc)
set(GIT_DESCRIBE_STRING "${VERSION}")
set(GIT_HASH_ARRAY "0")
set(HAS_CLANG_PRESERVE_ALL ON)
list(APPEND CMAKE_MODULE_PATH ${FEX}/Data/CMake)
include(CheckCXXCompilerFlag)
include(CheckCXXSourceCompiles)
include(LinkerGC)
add_compile_definitions(ARCHITECTURE_arm64=1 _LARGEFILE64_SOURCE FEX_DISABLE_TELEMETRY=1 FEX_HAS_PRESERVE_ALL_ATTR=1
  "FEX_PRESERVE_ALL_ATTR=__attribute__((preserve_all))" HAS_PROGRAM_INVOCATION_NAME=1 "GLOBAL_DATA_DIRECTORY=\"/\"")
include_directories(${FEX}/Source)

set(XXHASH_BUNDLED_MODE ON)
set(XXHASH_BUILD_XXHSUM OFF)
set(FMT_INSTALL OFF)
add_subdirectory(${FEX}/External/unordered_dense unordered_dense)
add_subdirectory(${FEX}/External/xxhash/cmake_unofficial xxhash)
add_subdirectory(${FEX}/External/fmt fmt)
add_subdirectory(${FEX}/External/SoftFloat-3e softfloat)
add_subdirectory(${FEX}/External/cephes cephes)
add_subdirectory(${FEX}/FEXHeaderUtils headers)
add_subdirectory(${FEX}/CodeEmitter emitter)
add_subdirectory(${FEX}/FEXCore core)

set(COMMON ${FEX}/Source/Common)
add_library(host OBJECT ${COMMON}/HostFeatures.cpp ${COMMON}/CPUInfo.cpp ${COMMON}/Linux/LinuxVersion.cpp)
target_include_directories(host PRIVATE ${FEX}/External/range-v3/include)
target_link_libraries(host PRIVATE FEXCore_Base)

add_library(adapter OBJECT src/process.cpp src/thread.cpp src/state.cpp src/fault.cpp src/memory.cpp)
target_include_directories(adapter PRIVATE include)
target_compile_options(adapter PRIVATE -Wall -Wextra -Wno-unused-parameter -fno-exceptions)
target_link_libraries(adapter PRIVATE FEXCore_Base)

add_custom_target(x86run DEPENDS host adapter FEXCore FEXCore_Base JemallocDummy cephes_128bit)
