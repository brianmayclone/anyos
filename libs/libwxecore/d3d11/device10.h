// SPDX-License-Identifier: MIT
// D3D10.1 has no public immediate context. Commands operate on the device
// and texture directly, with the same synchronization and storage as D3D11.
#pragma once
#include "device.h"

extern const void *const d3d10_device_methods[101], *const tex10_methods[13];
