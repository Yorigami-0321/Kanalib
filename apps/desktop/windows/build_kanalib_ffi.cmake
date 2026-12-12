# Build the Rust FFI library for the active Flutter configuration.
if(NOT DEFINED CARGO_EXECUTABLE OR NOT DEFINED WORKSPACE_ROOT OR NOT DEFINED BUILD_CONFIG)
  message(FATAL_ERROR "build_kanalib_ffi.cmake requires CARGO_EXECUTABLE, WORKSPACE_ROOT and BUILD_CONFIG")
endif()

set(cargo_args build -p kanalib-ffi)
if(NOT BUILD_CONFIG STREQUAL "Debug")
  list(APPEND cargo_args --release)
endif()

execute_process(
  COMMAND "${CARGO_EXECUTABLE}" ${cargo_args}
  WORKING_DIRECTORY "${WORKSPACE_ROOT}"
  RESULT_VARIABLE cargo_result)

if(NOT cargo_result EQUAL 0)
  message(FATAL_ERROR "cargo ${cargo_args} failed with exit code ${cargo_result}")
endif()
