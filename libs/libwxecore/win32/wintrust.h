// SPDX-License-Identifier: MIT
#pragma once
#include "runtime.h"
#include "authenticode.h"

typedef struct {
    u32 encoding;
    const u8 *encoded;
    u32 size;
    const void *info, *store;
} WxeCertContext;
_Static_assert(sizeof(WxeCertContext) == 20, "CERT_CONTEXT32");

// Two DWORDs retain FILETIME alignment in the 32-bit Windows structures.
typedef struct {
    u32 low, high;
} WxeFileTime;
int wxe_auth_time(AuthTime at, WxeFileTime *out);
u32 wxe_auth_records(const AuthCertificate *const chain[3], const Signer *signer,
                     WxeCertContext *contexts, u8 *buffer);
