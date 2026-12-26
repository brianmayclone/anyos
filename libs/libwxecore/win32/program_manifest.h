// SPDX-License-Identifier: MIT
// Registration-free COM: what the manifest of the program and those of its
// private assemblies declare. Paths stay valid until the process ends.
#pragma once
#include <stdint.h>
typedef struct {
    const uint16_t *path, *model; // the server and its ThreadingModel, "" if absent
} ManifestClass;
int wxe_manifest_class(const void *clsid, ManifestClass *out);
int wxe_manifest_proxy(const void *iid, void *clsid);
const uint16_t *wxe_manifest_typelib(const void *id, uint16_t major, uint16_t minor);
// The type library that describes an interface.
const uint16_t *wxe_manifest_interface_library(const void *iid);
