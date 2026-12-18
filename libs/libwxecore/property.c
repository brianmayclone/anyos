// SPDX-License-Identifier: MIT
// Win64 property conversion and event rendering contexts.
#include "win32/automation.h"

#define EXPORT __declspec(dllexport)
__declspec(dllimport) void SetLastError(u32);
__declspec(dllimport) void Sleep(u32);

EXPORT u32 VariantToString(const Variant *value, u16 *out, u32 capacity) {
    if (!out || !capacity)
        return 0x80070057;
    Variant text = {0};
    u32 hr = VariantChangeType(&text, value, 2, VT_BSTR);
    if (!hr) {
        u32 length = SysStringLen(text.string);
        if (length >= capacity)
            hr = 0x8007007a;
        else {
            for (u32 i = 0; i < length; ++i)
                out[i] = text.string[i];
            out[length] = 0;
        }
    }
    VariantClear(&text);
    if (hr)
        out[0] = 0;
    return hr;
}

typedef uintptr_t Handle;
static Handle failure(u32 code) {
    SetLastError(code);
    return 0;
}

// A certificate choice requires an interactive store provider. Never
// silently select an identity when that provider is unavailable.
EXPORT Handle CryptUIDlgSelectCertificateFromStore(Handle store, Handle owner, const u16 *title,
        const u16 *message, u32 columns, u32 reserved, void *data) {
    (void)owner;
    (void)title;
    (void)message;
    (void)columns;
    return failure(!store || reserved || data ? 87 : 50);
}

typedef struct {
    Handle id;
    u32 kind;
} Context;
static Context contexts[32];
static u32 generation, lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }

EXPORT Handle EvtCreateRenderContext(u32 count, const u16 *const *paths, u32 kind) {
    if (kind > 2 || (count && (!paths || kind)))
        return failure(87);
    if (!kind)
        return failure(50); // No XPath projection provider yet.
    enter();
    for (u32 i = 0; i < 32; ++i) {
        if (contexts[i].id)
            continue;
        Handle id = 0x5700000000ULL | ((Handle)(++generation & 0x7ffffff) << 5) | i;
        contexts[i] = (Context){id, kind};
        leave();
        return id;
    }
    leave();
    return failure(8);
}

EXPORT int EvtClose(Handle id) {
    enter();
    Context *ctx = &contexts[id & 31];
    int valid = id && ctx->id == id;
    if (valid)
        ctx->id = 0;
    leave();
    return valid ? 1 : (int)failure(6);
}

// Native ASL logs are not EVTX channels. Do not return an empty query
// as if a missing channel had been successfully opened.
EXPORT Handle EvtQuery(Handle session, const u16 *path, const u16 *query, u32 flags) {
    if ((!path && !query) || (flags & 3) == 3 || (flags & 0x300) == 0x300)
        return failure(87);
    if (session || !path)
        return failure(50);
    return failure((flags & 2) ? 50 : 15007); // ERROR_EVT_CHANNEL_NOT_FOUND
}
EXPORT int EvtNext(Handle query, u32 count, Handle *events, u32 timeout, u32 flags, u32 *returned) {
    (void)timeout;
    (void)query;
    if (!count || !events || !returned || flags)
        return (int)failure(87);
    *returned = 0;
    return (int)failure(6); // No query/subscription handles can be issued yet.
}
EXPORT int EvtRender(Handle context, Handle event, u32 flags, u32 size, void *out, u32 *used, u32 *count) {
    (void)event;
    if (flags > 2 || !used || !count || (size && !out) || (flags && context))
        return (int)failure(87);
    *used = *count = 0;
    return (int)failure(6);
}
