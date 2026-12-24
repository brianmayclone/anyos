// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
// Load the library registered below HKEY_CLASSES_ROOT\TypeLib.
uint32_t wxe_load_registered_library(const void *id, uint16_t major, uint16_t minor, uint32_t locale, void **out);
// Load the library named by HKEY_CLASSES_ROOT\Interface\{iid}\TypeLib.
uint32_t wxe_load_interface_library(const void *iid, void **out);
// Add the interfaces of a library from LoadTypeLib to HKEY_CLASSES_ROOT\Interface.
int wxe_register_interfaces(const void *library, const void *id, const uint16_t *version);
// The contents of a library from LoadTypeLib, valid until its release.
const void *wxe_library_bytes(const void *library, uint32_t *length);
