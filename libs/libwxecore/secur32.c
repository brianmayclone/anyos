// SPDX-License-Identifier: MIT
// SSPI exports forward to the process-local Win64 Schannel implementation.
#include <stdint.h>
#include <stddef.h>
#define EXPORT __declspec(dllexport)
#include "identity.h"

// No session records are kept, so there is never a buffer to give back.
EXPORT unsigned LsaGetLogonSessionData(const void *id, void **out) {
    if (!id || !out) return 0xc000000d;
    *out = NULL;
    return 0xc0000002; // STATUS_NOT_IMPLEMENTED
}
EXPORT unsigned LsaFreeReturnBuffer(void *buffer) { return buffer ? 0xc000000d : 0; }
