# Stage a pinned upstream artifact for full OS images only. In offline builds
# point ANYOS_MCP_MODEL_FILE at a verified GGUF or disable the bundled model.
option(ANYOS_MCP_MODEL "Bundle the local System MCP model" ON)
set(ANYOS_MCP_MODEL_FILE "" CACHE FILEPATH "Existing Qwen2.5 0.5B Instruct Q8_0 GGUF")
set(_mcp_dir "${SYSROOT_DIR}/System/Library/Models")
set(_mcp_name "qwen2.5-0.5b-instruct-q8_0.gguf")
set(_mcp_output "${_mcp_dir}/${_mcp_name}")
if(ANYOS_MCP_MODEL)
  foreach(asset Qwen-NOTICE.txt Qwen-LICENSE.txt)
    configure_file("${CMAKE_SOURCE_DIR}/sysroot/System/Library/Models/${asset}"
                   "${_mcp_dir}/${asset}" COPYONLY)
  endforeach()
  add_custom_command(
    OUTPUT "${_mcp_output}"
    COMMAND "${CMAKE_COMMAND}" "-DINPUT=${ANYOS_MCP_MODEL_FILE}"
            "-DOUTPUT=${_mcp_output}" "-DNAME=${_mcp_name}"
            -P "${CMAKE_SOURCE_DIR}/cmake/StageMcpModel.cmake"
    DEPENDS "${CMAKE_SOURCE_DIR}/cmake/StageMcpModel.cmake" ${ANYOS_MCP_MODEL_FILE}
    COMMENT "Verifying and staging the System MCP model"
    VERBATIM)
  list(APPEND RUST_USER_BINS "${_mcp_output}")
else()
  file(REMOVE "${_mcp_output}")
endif()
