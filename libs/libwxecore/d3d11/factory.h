// SPDX-License-Identifier: MIT
// DXGI factories: the ones of a device and the ones an application creates.
#pragma once
#include "adapter.h"

extern const void *const dx_factory_methods[29];

Hr factory_query(Object *f, const Guid *iid, void **out);
__declspec(dllexport) Hr CreateDXGIFactory1(const Guid *id, void **out);
