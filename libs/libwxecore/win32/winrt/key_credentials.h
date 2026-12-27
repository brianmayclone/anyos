// SPDX-License-Identifier: MIT
// KeyCredentialManager: keys behind Windows Hello. There is no such device, so
// programs hear that it is not supported and offer their other ways.
#pragma once
#include "object.h"
u32 rt_key_credentials_activation(const u16 *name, u32 length, const RtId *, void **out);
