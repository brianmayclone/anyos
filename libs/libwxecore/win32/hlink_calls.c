// SPDX-License-Identifier: MIT
// PE32+: the functions of HLINK.DLL around links: making them from texts,
// data and .url files, and following them.
#include "hlink.h"
typedef struct { u16 clipboard; void *device; u32 aspect; int32_t index; u32 medium; } Format;
typedef struct { u32 kind; void *data; void *owner; } Medium;
u32 RegisterClipboardFormatW(const u16 *);
u32 CreateStreamOnHGlobal(void *, int, void **);
void ReleaseStgMedium(Medium *);
size_t GlobalSize(void *);
u32 GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
u32 GetFileAttributesW(const u16 *);
u32 GetPrivateProfileStringW(const u16 *, const u16 *, const u16 *, u16 *, u32, const u16 *);
int WritePrivateProfileStringW(const u16 *, const u16 *, const u16 *, const u16 *);
DISPATCH_IMPORT u32 GetLastError(void);
static const Guid unknown_id = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, stream_id = {0x109, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    link_id = LINK_GUID(0xc3), authenticate_id = LINK_GUID(0xd0), negotiate_id = LINK_GUID(0xd2), services_id = LINK_GUID(0xcb);
enum { MEMORY = 1, STREAM = 4, ADDRESS = 2084, PATH = 1024, ABSOLUTE = 1 };

EXPORT u32 HlinkCreateBrowseContext(void *, const Guid *, void **);

EXPORT u32 HlinkCreateFromString(const u16 *target, const u16 *location, const u16 *friendly, void *site, u32 data, void *outer,
                                 const Guid *iid, void **out) {
    return link_create(target, location, friendly, site, data, outer, iid, out);
}
EXPORT u32 HlinkCreateFromMoniker(void *target, const u16 *location, const u16 *friendly, void *site, u32 data, void *outer,
                                  const Guid *iid, void **out) {
    u16 *name = NULL;
    if (!out) return LINK_POINTER;
    *out = NULL;
    u32 hr = target ? link_name(target, &name) : 0;
    if (!hr) hr = link_create(name, location, friendly, site, data, outer, iid, out);
    free(name);
    return hr;
}
EXPORT u32 HlinkClone(void *link, const Guid *iid, void *site, u32 data, void **out) {
    u16 *target = NULL, *location = NULL, *text = NULL;
    void *copy = NULL;
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (!link || !iid) return LINK_BAD_ARG;
    u32 hr = METHOD(link, 8, u32, u16 **, u16 **)(link, 0, &target, &location);
    if (!link_bad(hr)) hr = link_create(target, location, NULL, site, data, NULL, &link_id, &copy);
    static const u8 get[] = {10, 12, 16}, set[] = {9, 11, 15}; // friendly name, frame, parameters
    for (unsigned i = 0; !link_bad(hr) && i < 3; ++i) {
        hr = i ? METHOD(link, get[i], u16 **)(link, &text) : METHOD(link, get[i], u32, u16 **)(link, 0, &text);
        if (!link_bad(hr) && text) hr = METHOD(copy, set[i], const u16 *)(copy, text);
        free(text), text = NULL;
    }
    if (!link_bad(hr)) hr = METHOD(copy, 0, const Guid *, void **)(copy, iid, out);
    link_drop(copy), free(target), free(location);
    return hr;
}

// ---- the clipboard ----
static Format format_of(const u16 *name, u32 media) { return (Format){(u16)RegisterClipboardFormatW(name), NULL, 1, -1, media}; }
EXPORT u32 HlinkQueryCreateFromData(void *data) {
    if (!data) return LINK_BAD_ARG;
    const Format link = format_of(L"Hyperlink", MEMORY | STREAM), address = format_of(L"UniformResourceLocatorW", MEMORY);
    return METHOD(data, 5, const Format *)(data, &link) && METHOD(data, 5, const Format *)(data, &address) ? LINK_FALSE : 0;
}
static u32 from_stream(void *stream, void *site, u32 site_data, const Guid *iid, void **out) {
    Guid class;
    void *link = NULL, *persist = NULL;
    u32 got = 0, hr = METHOD(stream, 3, void *, u32, u32 *)(stream, &class, 16, &got);
    if (link_bad(hr) || got != 16) return LINK_BAD_DATA;
    if (!link_same(&class, &authenticate_id)) return LINK_BAD_DATA; // the class of links has the same number
    hr = link_create(NULL, NULL, NULL, site, site_data, NULL, &link_id, &link);
    if (!hr) hr = METHOD(link, 0, const Guid *, void **)(link, &stream_id, &persist);
    if (!hr) hr = METHOD(persist, 5, void *)(persist, stream);
    if (!hr) hr = METHOD(link, 0, const Guid *, void **)(link, iid, out);
    link_drop(persist), link_drop(link);
    return hr;
}
EXPORT u32 HlinkCreateFromData(void *data, void *site, u32 site_data, void *outer, const Guid *iid, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (!data || !iid) return LINK_BAD_ARG;
    if (outer) return LINK_NO_OUTER;
    Medium medium = {0};
    Format format = format_of(L"Hyperlink", MEMORY | STREAM);
    u32 hr = METHOD(data, 3, const Format *, Medium *)(data, &format, &medium);
    if (!hr) {
        void *stream = medium.kind == STREAM ? link_hold(medium.data) : NULL;
        if (!stream && medium.kind == MEMORY) hr = CreateStreamOnHGlobal(medium.data, 0, &stream);
        if (!hr) hr = stream ? from_stream(stream, site, site_data, iid, out) : LINK_BAD_DATA;
        link_drop(stream);
        ReleaseStgMedium(&medium);
        return hr;
    }
    format = format_of(L"UniformResourceLocatorW", MEMORY);
    hr = METHOD(data, 3, const Format *, Medium *)(data, &format, &medium);
    if (hr) return hr;
    if (medium.kind != MEMORY) return ReleaseStgMedium(&medium), LINK_BAD_DATA;
    const size_t room = GlobalSize(medium.data) / 2;
    const u16 *text = GlobalLock(medium.data);
    size_t n = 0;
    while (text && n < room && text[n]) ++n;
    hr = n && n < room ? link_create(text, NULL, NULL, site, site_data, NULL, iid, out) : LINK_BAD_DATA;
    if (text) GlobalUnlock(medium.data);
    ReleaseStgMedium(&medium);
    return hr;
}

// ---- following ----
EXPORT u32 HlinkNavigate(void *link, void *frame, u32 flags, void *context, void *callback, void *browse) {
    if (!link) return LINK_BAD_ARG;
    return frame ? METHOD(frame, 5, u32, void *, void *, void *)(frame, flags, context, callback, link)
                 : METHOD(link, 14, u32, void *, void *, void *)(link, flags, context, callback, browse);
}
EXPORT u32 HlinkNavigateToStringReference(const u16 *target, const u16 *location, void *site, u32 data, void *frame, u32 flags,
                                          void *context, void *callback, void *browse) {
    void *link;
    u32 hr = link_create(target, location, NULL, site, data, NULL, &link_id, &link);
    if (hr) return hr;
    hr = HlinkNavigate(link, frame, flags, context, callback, browse);
    link_drop(link);
    return hr;
}
EXPORT u32 HlinkOnNavigate(void *frame, void *browse, u32 flags, void *target, const u16 *location, const u16 *friendly, u32 *id) {
    u32 hr = 0;
    if (browse) hr = METHOD(browse, 9, u32, void *, const u16 *, const u16 *, u32 *)(browse, flags, target, location, friendly, id);
    if (!link_bad(hr) && frame)
        hr = METHOD(frame, 6, u32, void *, const u16 *, const u16 *, u32)(frame, flags, target, location, friendly, 0);
    return hr;
}
EXPORT u32 HlinkUpdateStackItem(void *frame, void *browse, u32 id, void *target, const u16 *location, const u16 *friendly) {
    if (!frame && !browse) return LINK_BAD_ARG;
    return METHOD(frame ? frame : browse, frame ? 7 : 10, u32, void *, const u16 *, const u16 *)(frame ? frame : browse, id, target,
                                                                                                 location, friendly);
}
// What is loaded in the background belongs to the moniker itself.
EXPORT u32 HlinkResolveMonikerForData(void *target, u32 reserved, void *context, u32 count, void *formats, void *callback, void *base) {
    (void)reserved, (void)context, (void)count, (void)formats, (void)callback, (void)base;
    return target ? LINK_NOT_DONE : LINK_BAD_ARG;
}
EXPORT u32 HlinkResolveStringForData(const u16 *target, u32 reserved, void *context, u32 count, void *formats, void *callback, void *base) {
    (void)reserved, (void)context, (void)count, (void)formats, (void)callback, (void)base;
    return target ? LINK_NOT_DONE : LINK_BAD_ARG;
}
EXPORT u32 HlinkOnRenameDocument(u32 reserved, void *browse, void *before, void *after) {
    (void)reserved, (void)browse;
    return before && after ? LINK_NOT_DONE : LINK_BAD_ARG;
}
EXPORT u32 HlinkPreprocessMoniker(void *context, void *in, void **out) {
    (void)context;
    if (!out) return LINK_POINTER;
    *out = link_hold(in);
    return in ? 0 : LINK_BAD_ARG;
}

// ---- texts ----
EXPORT u32 HlinkParseDisplayName(void *context, const u16 *name, int may_be_relative, u32 *eaten, void **out) {
    (void)context;
    if (!name || !*name || !eaten || !out) return LINK_BAD_ARG;
    u16 whole[PATH];
    const u16 *text = name;
    *out = NULL, *eaten = 0;
    if (!link_scheme(name) && !may_be_relative) {
        u32 n = GetFullPathNameW(name, PATH, whole, NULL);
        if (!n || n >= PATH) return LINK_BAD_ARG;
        text = whole;
    }
    u32 hr = link_moniker(text, out);
    if (!hr) *eaten = (u32)link_length(name);
    return hr;
}
EXPORT u32 HlinkTranslateURL(const u16 *address, u32 flags, u16 **out) {
    if (!address || !out || flags & ~1u) return LINK_BAD_ARG;
    *out = NULL;
    if (link_scheme(address) || flags & 1) return LINK_FALSE; // HLTRANSLATEF_DONTAPPLYDEFAULTPREFIX
    const u16 *prefix = link_begins(address, "www.") ? L"http://" : link_begins(address, "ftp.") ? L"ftp://" : NULL;
    if (!prefix) return LINK_FALSE;
    return (*out = link_join(prefix, 0, address)) ? 0 : LINK_OOM;
}
// <name=value><other="value">
EXPORT u32 HlinkGetValueFromParams(const u16 *params, const u16 *name, u16 **out) {
    if (!params || !name || !*name || !out) return LINK_BAD_ARG;
    *out = NULL;
    const size_t length = link_length(name);
    for (const u16 *p = params; *p;) {
        if (*p++ != '<') continue;
        const u16 *key = p;
        size_t n = 0;
        while (n < length && key[n] && (key[n] | (key[n] < 128 ? 32 : 0)) == (name[n] | (name[n] < 128 ? 32 : 0))) ++n;
        const u16 *value = key + n;
        const int found = n == length && *value == '=';
        while (*p && *p != '>') {
            if (*p++ != '"') continue;
            while (*p && *p != '"') ++p; // a '>' may stand between quotes
            if (*p) ++p;
        }
        if (!found) continue;
        size_t bytes = (size_t)(p - ++value);
        if (bytes > 1 && *value == '"' && value[bytes - 1] == '"') ++value, bytes -= 2;
        if (!(*out = malloc((bytes + 1) * sizeof **out))) return LINK_OOM;
        __builtin_memcpy(*out, value, bytes * sizeof **out);
        (*out)[bytes] = 0;
        return 0;
    }
    return LINK_FAILED;
}
// No start page, search page or folder of visited pages belongs to links here.
EXPORT u32 HlinkGetSpecialReference(u32 which, u16 **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    return which > 2 ? LINK_BAD_ARG : LINK_FAILED;
}
EXPORT u32 HlinkSetSpecialReference(u32 which, const u16 *address) { return (void)address, which > 2 ? LINK_BAD_ARG : LINK_NOT_DONE; }

// ---- .url files ----
static int is_url_file(const u16 *name) {
    size_t n = link_length(name);
    return n > 4 && link_begins(name + n - 4, ".url");
}
EXPORT u32 HlinkIsShortcut(const u16 *file) { return !file ? LINK_BAD_ARG : is_url_file(file) ? 0 : LINK_FALSE; }
EXPORT u32 HlinkResolveShortcutToString(const u16 *file, u16 **target, u16 **location) {
    if (target) *target = NULL;
    if (location) *location = NULL;
    if (!file || !is_url_file(file)) return LINK_BAD_ARG;
    u16 path[PATH];
    // Without a folder the name would be looked up in the Windows folder.
    u32 n = GetFullPathNameW(file, PATH, path, NULL);
    if (!n || n >= PATH) return LINK_BAD_ARG;
    if (GetFileAttributesW(path) == UINT32_MAX) return 0x80070002u;
    u16 *text = malloc(ADDRESS * sizeof *text);
    if (!text) return LINK_OOM;
    if (!GetPrivateProfileStringW(L"InternetShortcut", L"URL", L"", text, ADDRESS, path)) return free(text), LINK_BAD_DATA;
    u16 *mark = text;
    while (*mark && *mark != '#') ++mark;
    const int split = *mark == '#';
    *mark = 0;
    u32 hr = target ? link_give(text, target) : 0;
    if (!hr && split && location && (hr = link_give(mark + 1, location)) && target) free(*target), *target = NULL;
    free(text);
    return hr;
}
EXPORT u32 HlinkResolveShortcutToMoniker(const u16 *file, void **target, u16 **location) {
    u16 *text;
    if (!target) return LINK_POINTER;
    *target = NULL;
    u32 hr = HlinkResolveShortcutToString(file, &text, location);
    if (!hr) hr = link_moniker(text, target);
    free(text);
    return hr;
}
EXPORT u32 HlinkResolveShortcut(const u16 *file, void *site, u32 data, void *outer, const Guid *iid, void **out) {
    u16 *text, *location;
    if (!out) return LINK_POINTER;
    *out = NULL;
    u32 hr = HlinkResolveShortcutToString(file, &text, &location);
    if (!hr) hr = link_create(text, location, NULL, site, data, outer, iid, out);
    free(text), free(location);
    return hr;
}
EXPORT u32 HlinkCreateShortcutFromString(u32 flags, const u16 *target, const u16 *location, const u16 *folder, const u16 *name,
                                         u16 **out, u32 reserved) {
    enum { ONLY_NAME = 1, UNIQUE = 4, KNOWN = 15 };
    if (out) *out = NULL;
    if (!target || !*target || reserved || flags & ~(u32)KNOWN) return LINK_BAD_ARG;
    if (!name || !*name) name = target;
    u16 file[80];
    unsigned n = 0;
    for (const u16 *s = name; *s && n < 70; ++s) {
        // The name comes from a page or a document and must stay in the folder.
        static const char forbidden[] = "\\/:*?\"<>|";
        int plain = *s >= 32;
        for (const char *f = forbidden; *f; ++f) plain &= *s != (u8)*f;
        file[n++] = plain ? *s : '_';
    }
    file[n] = 0;
    if (n > 4 && link_begins(file + n - 4, ".url")) file[n -= 4] = 0;
    u16 *base = folder && *folder ? link_join(folder, '\\', file) : link_copy(file), *path = NULL;
    u32 hr = base ? 0 : LINK_OOM;
    for (u32 number = 1; !hr; ++number) {
        u16 ending[] = L" (000).url";
        ending[2] += number / 100, ending[3] += number / 10 % 10, ending[4] += number % 10;
        free(path);
        path = link_join(base, 0, number > 1 ? ending : L".url");
        if (!path) hr = LINK_OOM;
        else if (GetFileAttributesW(path) == UINT32_MAX) break;
        else if (!(flags & UNIQUE) || number == 999) hr = 0x80070050u; // ERROR_FILE_EXISTS
    }
    if (!hr && !(flags & ONLY_NAME)) {
        u16 whole[PATH], *address = location && *location ? link_join(target, '#', location) : link_copy(target);
        u32 length = GetFullPathNameW(path, PATH, whole, NULL);
        if (!address) hr = LINK_OOM;
        else if (!length || length >= PATH) hr = LINK_BAD_ARG;
        else if (!WritePrivateProfileStringW(L"InternetShortcut", L"URL", address, whole)) hr = 0x80070000u | GetLastError();
        free(address);
    }
    if (!hr && out) *out = path, path = NULL;
    free(path), free(base);
    return hr;
}
EXPORT u32 HlinkCreateShortcutFromMoniker(u32 flags, void *target, const u16 *location, const u16 *folder, const u16 *name,
                                          u16 **out, u32 reserved) {
    u16 *text = NULL;
    if (out) *out = NULL;
    if (!target) return LINK_BAD_ARG;
    u32 hr = link_name(target, &text);
    if (!hr) hr = HlinkCreateShortcutFromString(flags, text, location, folder, name, out, reserved);
    free(text);
    return hr;
}
EXPORT u32 HlinkCreateShortcut(u32 flags, void *link, const u16 *folder, const u16 *name, u16 **out, u32 reserved) {
    u16 *target = NULL, *location = NULL, *friendly = NULL;
    if (out) *out = NULL;
    if (!link) return LINK_BAD_ARG;
    u32 hr = METHOD(link, 8, u32, u16 **, u16 **)(link, ABSOLUTE, &target, &location);
    if (!hr && (flags & 2 || !name)) METHOD(link, 10, u32, u16 **)(link, 0, &friendly); // USEFILENAMEFROMFRIENDLYNAME
    if (!hr) hr = HlinkCreateShortcutFromString(flags, target, location, folder, friendly ? friendly : name, out, reserved);
    free(target), free(location), free(friendly);
    return hr;
}

// ---- headers and an account for a download ----
typedef struct {
    const void *const *vt, *const *authenticate, *const *services;
    u32 refs;
    uintptr_t window;
    u16 *headers, *user, *password;
} Extras;
static u32 x_add(Extras *x) { return __atomic_add_fetch(&x->refs, 1, __ATOMIC_RELAXED); }
static void forget(u16 *secret) {
    for (u16 volatile *s = secret; s && *s; ++s) *s = 0;
    free(secret);
}
static u32 x_release(Extras *x) {
    u32 left = __atomic_sub_fetch(&x->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) free(x->headers), free(x->user), forget(x->password), free(x);
    return left;
}
static u32 x_query(Extras *x, const Guid *iid, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (!iid) return LINK_BAD_ARG;
    if (link_same(iid, &unknown_id) || link_same(iid, &negotiate_id)) *out = x;
    else if (link_same(iid, &authenticate_id)) *out = &x->authenticate;
    else if (link_same(iid, &services_id)) *out = &x->services;
    else return LINK_NO_INTERFACE;
    x_add(x);
    return 0;
}
static u32 x_begin(Extras *x, const u16 *url, const u16 *headers, u32 reserved, u16 **out) {
    (void)url, (void)headers, (void)reserved;
    return out ? link_give(x->headers, out) : LINK_BAD_ARG;
}
static u32 x_response(Extras *x, u32 code, const u16 *answer, const u16 *request, u16 **out) {
    (void)x, (void)code, (void)answer, (void)request;
    if (out) *out = NULL;
    return 0;
}
#define EXTRAS(member) ((Extras *)((char *)self - offsetof(Extras, member)))
static u32 a_query(void *self, const Guid *iid, void **out) { return x_query(EXTRAS(authenticate), iid, out); }
static u32 a_add(void *self) { return x_add(EXTRAS(authenticate)); }
static u32 a_release(void *self) { return x_release(EXTRAS(authenticate)); }
static u32 a_ask(void *self, uintptr_t *window, u16 **user, u16 **password) {
    Extras *x = EXTRAS(authenticate);
    if (!window || !user || !password) return LINK_BAD_ARG;
    *window = x->window, *password = NULL;
    u32 hr = link_give(x->user, user);
    if (!hr && (hr = link_give(x->password, password))) free(*user), *user = NULL;
    return hr;
}
static u32 s_query(void *self, const Guid *iid, void **out) { return x_query(EXTRAS(services), iid, out); }
static u32 s_add(void *self) { return x_add(EXTRAS(services)); }
static u32 s_release(void *self) { return x_release(EXTRAS(services)); }
static u32 s_headers(void *self, const u16 *text) {
    u16 *copy;
    u32 hr = link_give(text, &copy);
    if (!hr) free(EXTRAS(services)->headers), EXTRAS(services)->headers = copy;
    return hr;
}
static u32 s_account(void *self, uintptr_t window, const u16 *user, const u16 *password) {
    Extras *x = EXTRAS(services);
    u16 *a, *b;
    u32 hr = link_give(user, &a);
    if (hr || (hr = link_give(password, &b))) return free(a), hr;
    free(x->user), forget(x->password);
    x->window = window, x->user = a, x->password = b;
    return 0;
}
static const void *const negotiate_methods[] = {x_query, x_add, x_release, x_begin, x_response},
    *const authenticate_methods[] = {a_query, a_add, a_release, a_ask},
    *const services_methods[] = {s_query, s_add, s_release, s_headers, s_account};
EXPORT u32 HlinkCreateExtensionServices(const u16 *headers, uintptr_t window, const u16 *user, const u16 *password, void *outer,
                                        const Guid *iid, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (outer) return LINK_NO_OUTER;
    Extras *x = malloc(sizeof *x);
    if (!x) return LINK_OOM;
    *x = (Extras){.vt = negotiate_methods, .authenticate = authenticate_methods, .services = services_methods, .refs = 1};
    u32 hr = s_headers(&x->services, headers);
    if (!hr) hr = s_account(&x->services, window, user, password);
    if (!hr) hr = x_query(x, iid, out);
    x_release(x);
    return hr;
}

// ---- CoCreateInstance: a link that OleLoadFromStream reads back ----
typedef struct { const void *const *vt; int browse; } Factory;
static const Guid factory_id = {1, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, browse_class = LINK_GUID(0xd1);
static u32 f_query(Factory *f, const Guid *iid, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (!iid) return LINK_BAD_ARG;
    if (!link_same(iid, &unknown_id) && !link_same(iid, &factory_id)) return LINK_NO_INTERFACE;
    *out = f;
    return 0;
}
static u32 f_ref(Factory *f) { return (void)f, 1; }
static u32 f_create(Factory *f, void *outer, const Guid *iid, void **out) {
    return f->browse ? HlinkCreateBrowseContext(outer, iid, out) : link_create(NULL, NULL, NULL, NULL, 0, outer, iid, out);
}
static u32 f_lock(Factory *f, int lock) { return (void)f, (void)lock, 0; }
static const void *const factory_methods[] = {f_query, f_ref, f_ref, f_create, f_lock};
static Factory factories[] = {{factory_methods, 0}, {factory_methods, 1}};
u32 wxe_hlink_factory(const u8 *class, const u8 *iid, void **out) {
    // The class of links has the number of IAuthenticate.
    if (link_same(class, &authenticate_id)) return f_query(&factories[0], (const Guid *)iid, out);
    if (link_same(class, &browse_class)) return f_query(&factories[1], (const Guid *)iid, out);
    return 0x80040154u; // REGDB_E_CLASSNOTREG
}
