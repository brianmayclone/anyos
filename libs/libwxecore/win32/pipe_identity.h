// SPDX-License-Identifier: MIT
#ifndef WXE_PIPE_IDENTITY_H
#define WXE_PIPE_IDENTITY_H
#include <stdint.h>
// This thread takes the identity of a caller that the kernel has described.
// The limits only ever subtract from the rights of this process.
int wxe_impersonate_caller(uint32_t principal, uint64_t limits, uint32_t level);
#endif
