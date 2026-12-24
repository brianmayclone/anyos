// SPDX-License-Identifier: MIT
// IDXGIDevice to IDXGIDevice3 of a Direct3D device.
#pragma once
#include "device.h"

extern const Guid dx_device_id, dx_device1, dx_device2, dx_device3;
extern const void *const dx_device_methods[18];

D3DDevice *dx_owner(Object *dx);
