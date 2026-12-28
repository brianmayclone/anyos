// SPDX-License-Identifier: MIT
// CreateUri of urlmon.dll: an address in its parts, as an IUri that never
// changes. Nothing here opens a connection.
#include "dispatcher.h"
#include "uri.h"
#include "uri_parts.h"
#define API __stdcall
void *API CoTaskMemAlloc(size_t);
void API CoTaskMemFree(void *);
u16 *API SysAllocStringLen(const u16 *, u32);
void API SysFreeString(u16 *);

enum { MISSING = 1, NOT_IMPL = 0x80004001u, NO_INTERFACE = 0x80004002u, POINTER = 0x80004003u, OOM = 0x8007000eu,
       INVALID = 0x80070057u };
typedef struct { const void *const *vt; u32 refs; UriParts parts; u16 text[]; } Uri;
static const u32 own_id[4] = {0xa39ee748, 0x48176a27, 0x9113f2a6, 0x9058ef4b};

static u32 API query(Uri *u, const u32 *iid, void **out) {
    static const u32 unknown[4] = {0, 0, 0xc0, 0x46000000};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (__builtin_memcmp(iid, unknown, 16) && __builtin_memcmp(iid, own_id, 16)) return NO_INTERFACE;
    __atomic_add_fetch(&u->refs, 1, __ATOMIC_RELAXED);
    *out = u;
    return 0;
}
static u32 API add_ref(Uri *u) { return __atomic_add_fetch(&u->refs, 1, __ATOMIC_RELAXED); }
static u32 API release(Uri *u) {
    u32 left = __atomic_sub_fetch(&u->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) CoTaskMemFree(u);
    return left;
}
// A part that the address does not have is an empty text and S_FALSE.
static u32 API get_text(Uri *u, u32 property, u16 **out, u32 flags) {
    if (!out) return POINTER;
    *out = NULL;
    if (property >= URI_TEXTS || flags & ~1u) return INVALID;
    const UriPart *part = u->parts.text + property;
    *out = SysAllocStringLen(u->text + part->at, part->n);
    return !*out ? OOM : part->there ? 0 : MISSING;
}
static u32 API get_length(Uri *u, u32 property, u32 *out, u32 flags) {
    if (!out) return POINTER;
    *out = 0;
    if (property >= URI_TEXTS || flags & ~1u) return INVALID;
    *out = u->parts.text[property].n;
    return u->parts.text[property].there ? 0 : MISSING;
}
static u32 API get_number(Uri *u, u32 property, u32 *out, u32 flags) {
    (void)flags;
    if (!out) return POINTER;
    *out = 0;
    switch (property) {
    case URI_HOST_TYPE: *out = u->parts.host_type; return u->parts.text[URI_HOST].there ? 0 : MISSING;
    case URI_PORT: *out = u->parts.port; return u->parts.has_port ? 0 : MISSING;
    case URI_SCHEME: *out = u->parts.scheme; return u->parts.text[URI_SCHEME_NAME].there ? 0 : MISSING;
    default: return INVALID; // the zone has a function of its own, which Windows lacks too
    }
}
static u32 properties(const Uri *u) {
    u32 bits = 0;
    for (u32 i = 0; i < URI_TEXTS; ++i) bits |= (u32)u->parts.text[i].there << i;
    bits |= (u32)u->parts.text[URI_HOST].there << URI_HOST_TYPE | (u32)u->parts.has_port << URI_PORT;
    return bits | (u32)u->parts.text[URI_SCHEME_NAME].there << URI_SCHEME;
}
static u32 API has(Uri *u, u32 property, int *out) {
    if (!out) return INVALID;
    *out = property < 32 ? properties(u) >> property & 1 : 0;
    return property > URI_ZONE ? INVALID : 0;
}
#define TEXT(name, property) \
    static u32 API name(Uri *u, u16 **out) { return get_text(u, property, out, 0); }
TEXT(absolute, URI_ABSOLUTE)
TEXT(authority, URI_AUTHORITY)
TEXT(display, URI_DISPLAY)
TEXT(domain, URI_DOMAIN)
TEXT(extension, URI_EXTENSION)
TEXT(fragment, URI_FRAGMENT)
TEXT(host, URI_HOST)
TEXT(password, URI_PASSWORD)
TEXT(path, URI_PATH)
TEXT(path_and_query, URI_PATH_AND_QUERY)
TEXT(query_text, URI_QUERY)
TEXT(raw, URI_RAW)
TEXT(scheme_name, URI_SCHEME_NAME)
TEXT(user_info, URI_USER_INFO)
TEXT(user_name, URI_USER_NAME)
static u32 API host_type(Uri *u, u32 *out) { return get_number(u, URI_HOST_TYPE, out, 0); }
static u32 API port(Uri *u, u32 *out) { return get_number(u, URI_PORT, out, 0); }
static u32 API scheme(Uri *u, u32 *out) { return get_number(u, URI_SCHEME, out, 0); }
static u32 API zone(Uri *u, u32 *out) {
    (void)u;
    if (!out) return POINTER;
    *out = 0xffffffffu; // URLZONE_INVALID
    return NOT_IMPL;
}
static u32 API get_properties(Uri *u, u32 *out) { return out ? *out = properties(u), 0 : INVALID; }
static u32 API is_equal(Uri *u, void *other, int *out) {
    if (!out) return POINTER;
    *out = 0;
    if (!other) return 0;
    u16 *theirs = NULL;
    const UriPart *mine = u->parts.text + URI_ABSOLUTE;
    u32 hr = ((u32 (API *)(void *, u16 **))(*(void ***)other)[7])(other, &theirs);
    if ((int)hr >= 0 && theirs) {
        u32 n = 0;
        while (n < mine->n && theirs[n] == u->text[mine->at + n]) ++n;
        *out = n == mine->n && !theirs[n];
    }
    SysFreeString(theirs);
    return (int)hr < 0 ? hr : 0;
}

u32 WIN(CreateUri, 16) CreateUri(const u16 *text, u32 flags, uintptr_t reserved, void **out) {
    static const void *const table[] = {
        query, add_ref, release, get_text, get_length, get_number, has, absolute, authority, display, domain,
        extension, fragment, host, password, path, path_and_query, query_text, raw, scheme_name, user_info,
        user_name, host_type, port, scheme, zone, get_properties, is_equal};
    if (!out) return INVALID;
    *out = NULL;
    if (!text || !*text || reserved || wxe_uri_conflict(flags)) return INVALID;
    size_t n = 0;
    while (text[n]) ++n;
    if (n > 1u << 20) return INVALID;
    size_t room = wxe_uri_room(n);
    Uri *u = CoTaskMemAlloc(sizeof *u + room * 2);
    if (!u) return OOM;
    __builtin_memset(u, 0, sizeof *u);
    u->vt = table, u->refs = 1;
    if (!wxe_uri_split(text, (u32)n, flags, &u->parts, u->text, (u32)room)) return CoTaskMemFree(u), INVALID;
    *out = u;
    return 0;
}
// The third part of an address can be given apart from it.
u32 WIN(CreateUriWithFragment, 20)
CreateUriWithFragment(const u16 *text, const u16 *fragment, u32 flags, uintptr_t reserved, void **out) {
    if (!out) return INVALID;
    *out = NULL;
    if (!text) return INVALID;
    if (!fragment || !*fragment) return CreateUri(text, flags, reserved, out);
    size_t n = 0, more = 0;
    while (text[n]) if (text[n++] == '#') return INVALID;
    while (fragment[more]) ++more;
    if (n > 1u << 20 || more > 1u << 20) return INVALID;
    int mark = *fragment != '#';
    u16 *both = CoTaskMemAlloc((n + more + 2) * 2);
    if (!both) return OOM;
    __builtin_memcpy(both, text, n * 2);
    if (mark) both[n++] = '#';
    __builtin_memcpy(both + n, fragment, (more + 1) * 2);
    u32 hr = CreateUri(both, flags, reserved, out);
    CoTaskMemFree(both);
    return hr;
}
u32 WIN(IsValidURL, 12) IsValidURL(void *context, const u16 *text, u32 reserved) {
    (void)context;
    if (!text || reserved) return INVALID;
    void *uri;
    u32 hr = CreateUri(text, 0, 0, &uri);
    if (hr) return hr == (u32)OOM ? hr : (u32)MISSING;
    release(uri);
    return 0;
}
