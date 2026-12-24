// SPDX-License-Identifier: MIT
// Interfaces of this process that only a registered type library describes.
#pragma once
// Reads the description `op` of the interface from a registered library, or
// from one that described another interface before. Returns its size or zero.
int wxe_registered_interface(const void *iid, unsigned op, void *target, unsigned capacity);
// In automation_reader.h: the description from the bytes of one library.
int wxe_library_metadata(const void *data, unsigned len, const void *iid, unsigned op, void *target, unsigned capacity);
