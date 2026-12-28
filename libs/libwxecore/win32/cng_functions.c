// SPDX-License-Identifier: MIT
// The list of functions CNG is configured for. Only TLS has one here: the
// cipher suites that schannel.c offers, in its order.
#include "dispatcher.h"
extern void *malloc(size_t);
extern void free(void *);

enum { INVALID_PARAMETER = 0xc000000du, NO_MEMORY = 0xc0000017u, BUFFER_TOO_SMALL = 0xc0000023u,
       NOT_FOUND = 0xc0000225u, LOCAL = 1, DOMAIN = 2, SCHANNEL_INTERFACE = 0x10002 };
// BearSSL's full client, without the kinds Windows has no name for
// (fixed ECDH keys, CCM_8 and ChaCha20 for TLS 1.2).
static const u16 suites[][48] = {
    L"TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256", L"TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256",
    L"TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384", L"TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384",
    L"TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256", L"TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256",
    L"TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384", L"TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384",
    L"TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA", L"TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA",
    L"TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA", L"TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA",
    L"TLS_RSA_WITH_AES_128_GCM_SHA256", L"TLS_RSA_WITH_AES_256_GCM_SHA384",
    L"TLS_RSA_WITH_AES_128_CBC_SHA256", L"TLS_RSA_WITH_AES_256_CBC_SHA256",
    L"TLS_RSA_WITH_AES_128_CBC_SHA", L"TLS_RSA_WITH_AES_256_CBC_SHA", L"TLS_RSA_WITH_3DES_EDE_CBC_SHA",
};
enum { SUITES = sizeof suites / sizeof *suites };
typedef struct { u32 count; const u16 **names; } Functions;

static int is_context(const u16 *name, const char *want) {
    for (; *want; ++name, ++want)
        if ((*name >= 'a' && *name <= 'z' ? *name - 32 : *name) != (uint8_t)*want) return 0;
    return !*name;
}
// The pointers and the names lie behind the head, in the same memory.
u32 WIN(BCryptEnumContextFunctions, 20) BCryptEnumContextFunctions(u32 table, const u16 *context, u32 kind, u32 *size,
                                                                   Functions **out) {
    if (!context || !size || !out || (table != LOCAL && table != DOMAIN)) return INVALID_PARAMETER;
    if (table != LOCAL || kind != SCHANNEL_INTERFACE || (!is_context(context, "SSL") && !is_context(context, "DEFAULT")))
        return NOT_FOUND;
    enum { NEEDED = sizeof(Functions) + SUITES * sizeof(u16 *) + sizeof suites };
    if (*out && *size < NEEDED) return *size = NEEDED, BUFFER_TOO_SMALL;
    Functions *f = *out ? *out : malloc(NEEDED);
    if (!f) return NO_MEMORY;
    f->count = SUITES;
    f->names = (const u16 **)(f + 1);
    u16 *text = (u16 *)(f->names + SUITES);
    for (u32 i = 0; i < SUITES; ++i) {
        f->names[i] = text;
        for (u32 j = 0; j < 48; ++j) *text++ = suites[i][j];
    }
    *size = NEEDED;
    *out = f;
    return 0;
}
void WIN(BCryptFreeBuffer, 4) BCryptFreeBuffer(void *buffer) { free(buffer); }
// The providers are built in and have no registration that could be listed.
u32 WIN(BCryptResolveProviders, 32)
    BCryptResolveProviders(const u16 *context, u32 kind, const u16 *function, const u16 *provider, u32 mode,
                           u32 flags, u32 *size, void **out) {
    (void)context, (void)kind, (void)function, (void)provider, (void)mode, (void)flags, (void)out;
    return size ? 0xc00000bbu : 0xc000000du;
}
