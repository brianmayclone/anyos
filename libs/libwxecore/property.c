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

// Beyond the kinds of render contexts of the interface.
enum { BOOKMARK = 0x100, CHANNELS, PUBLISHERS };
static Handle event_object(u32 kind) {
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

EXPORT Handle EvtCreateRenderContext(u32 count, const u16 *const *paths, u32 kind) {
    if (kind > 2 || (count && (!paths || kind)))
        return failure(87);
    if (!kind)
        return failure(50); // No XPath projection provider yet.
    return event_object(kind);
}
static int event_kind(Handle id, u32 kind) {
    enter();
    int same = id && contexts[id & 31].id == id && contexts[id & 31].kind == kind;
    leave();
    return same;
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

// Without channels there are no events, publishers or logs either. The
// lists are empty and everything addressed by name is reported missing.
enum { NO_MORE_ITEMS = 259, NO_PUBLISHER = 15002, NO_CHANNEL = 15007 };
EXPORT Handle EvtCreateBookmark(const u16 *xml) {
    return xml ? failure(50) : event_object(BOOKMARK);
}
EXPORT int EvtUpdateBookmark(Handle bookmark, Handle event) {
    (void)bookmark, (void)event;
    return (int)failure(6);
}
EXPORT Handle EvtSubscribe(Handle session, Handle signal, const u16 *path, const u16 *query, Handle bookmark,
                           void *context, void *callback, u32 flags) {
    (void)context, (void)bookmark;
    if ((!path && !query) || !signal == !callback || !(flags & 3))
        return failure(87);
    return failure(session || !path ? 50 : NO_CHANNEL);
}
EXPORT Handle EvtOpenLog(Handle session, const u16 *path, u32 flags) {
    if (!path || (flags != 1 && flags != 2))
        return failure(87);
    return failure(session || flags == 2 ? 50 : NO_CHANNEL);
}
EXPORT Handle EvtOpenChannelConfig(Handle session, const u16 *path, u32 flags) {
    if (!path || flags)
        return failure(87);
    return failure(session ? 50 : NO_CHANNEL);
}
EXPORT Handle EvtOpenPublisherMetadata(Handle session, const u16 *id, const u16 *file, u32 locale, u32 flags) {
    (void)locale;
    if ((!id && !file) || flags)
        return failure(87);
    return failure(session || file ? 50 : NO_PUBLISHER);
}
static Handle open_list(Handle session, u32 flags, u32 kind) {
    return flags ? failure(87) : session ? failure(50) : event_object(kind);
}
EXPORT Handle EvtOpenChannelEnum(Handle session, u32 flags) { return open_list(session, flags, CHANNELS); }
EXPORT Handle EvtOpenPublisherEnum(Handle session, u32 flags) { return open_list(session, flags, PUBLISHERS); }
static int next_name(Handle list, u32 kind, u32 *used) {
    if (!used)
        return (int)failure(87);
    *used = 0;
    return (int)failure(event_kind(list, kind) ? NO_MORE_ITEMS : 6);
}
EXPORT int EvtNextChannelPath(Handle list, u32 size, u16 *out, u32 *used) {
    (void)size, (void)out;
    return next_name(list, CHANNELS, used);
}
EXPORT int EvtNextPublisherId(Handle list, u32 size, u16 *out, u32 *used) {
    (void)size, (void)out;
    return next_name(list, PUBLISHERS, used);
}
// The remaining calls take handles that nothing above can return.
#define NO_HANDLE(type, name) \
    EXPORT type name(Handle first) { (void)first; return (type)failure(6); }
NO_HANDLE(int, EvtFormatMessage)
NO_HANDLE(int, EvtGetLogInfo)
NO_HANDLE(int, EvtGetChannelConfigProperty)
NO_HANDLE(int, EvtGetPublisherMetadataProperty)
NO_HANDLE(int, EvtGetEventMetadataProperty)
NO_HANDLE(int, EvtGetObjectArrayProperty)
NO_HANDLE(int, EvtGetObjectArraySize)
NO_HANDLE(Handle, EvtOpenEventMetadataEnum)
NO_HANDLE(Handle, EvtNextEventMetadata)
