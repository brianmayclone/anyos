// SPDX-License-Identifier: MIT
// SSPI exports forward to the process-local Win64 Schannel implementation.
#include <stdint.h>
#include <stddef.h>
#define EXPORT __declspec(dllexport)
#include "identity.h"
