// SPDX-License-Identifier: MIT
// IDXGIOutput up to version 6: the monitor of an adapter.
#pragma once
#include "adapter.h"

// The monitor belongs to the first adapter that a program finds.
Hr dx_output_of(DxBackend *backend, unsigned index, void **out);
// The monitor of a device whose creator did not name an adapter.
Hr dx_output(void **out);
