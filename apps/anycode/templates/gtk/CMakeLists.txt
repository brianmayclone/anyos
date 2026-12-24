cmake_minimum_required(VERSION 3.13)
project(@NAME@ @LANGUAGES@)

set(CMAKE_@LANGUAGE@_STANDARD @VERSION@)
set(CMAKE_@LANGUAGE@_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
add_compile_options(-Wall -Wextra -fno-omit-frame-pointer)

find_package(PkgConfig REQUIRED)
pkg_check_modules(GTK REQUIRED IMPORTED_TARGET gtk4)

# The windows become part of the program.
add_custom_command(
	OUTPUT resources.c
	COMMAND glib-compile-resources --generate-source --target=${CMAKE_CURRENT_BINARY_DIR}/resources.c
		--sourcedir=${CMAKE_CURRENT_SOURCE_DIR}/src ${CMAKE_CURRENT_SOURCE_DIR}/src/resources.xml
	DEPENDS src/resources.xml src/main_window.ui
)

add_executable(@NAME@ src/main.@ENDING@ src/main_window.@ENDING@ ${CMAKE_CURRENT_BINARY_DIR}/resources.c)
target_link_libraries(@NAME@ PRIVATE PkgConfig::GTK)
# GTK finds the functions named in the window files by their names.
set_target_properties(@NAME@ PROPERTIES ENABLE_EXPORTS ON)
