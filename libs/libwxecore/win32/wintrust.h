// SPDX-License-Identifier: MIT
#pragma once
#include "dispatcher.h"
#ifndef _M_IX86
typedef uint8_t u8;
#endif
#include "authenticode.h"

typedef struct {
    u32 encoding;
    const u8 *encoded;
    u32 size;
    const void *info, *store;
} WxeCertContext;
_Static_assert(sizeof(WxeCertContext) == 5 * sizeof(void *), "CERT_CONTEXT");

// Two DWORDs retain FILETIME alignment on both Windows ABIs.
typedef struct {
    u32 low, high;
} WxeFileTime;
int wxe_auth_time(AuthTime at, WxeFileTime *out);
u32 wxe_auth_records(const AuthCertificate *const chain[AUTH_CHAIN], const Signer *signer,
                     WxeCertContext *contexts, u8 *buffer);
u32 wxe_trust_catalog(Bytes bytes);
// Whether a context belongs to a verification that is still open.
int wxe_trust_owns(const WxeCertContext *context);
