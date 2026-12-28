// SPDX-License-Identifier: MIT
// How an OLE container makes its objects: new ones, links, and those that are
// loaded from a storage. An object has to run in the process that asks for it;
// a class that only has a server of its own is reported as not registered,
// because the handler that stands in for such a server does not exist.
#include "dispatcher.h"
typedef struct { u16 clipboard; void *device; u32 aspect; int32_t index; u32 medium; } Format;
typedef struct { u32 medium; void *data, *release; } Medium;
u32 CoCreateInstance(const void *, void *, u32, const void *, void **);
u32 ReadClassStg(void *, void *);
u32 WriteClassStg(void *, const void *);
u32 OleRun(void *);
u32 OleLoadFromStream(void *, const void *, void **);
u32 CreateFileMoniker(const u16 *, void **);
u32 GetClassFile(const u16 *, void *);
u32 RegisterClipboardFormatW(const u16 *);
void ReleaseStgMedium(Medium *);

enum { NO_INTERFACE = 0x80004002, POINTER = 0x80004003, BAD_ARG = 0x80070057, IN_PROCESS = 1 | 2,
       NO_FORMAT = 0x80040064, ON_STREAM = 4, ON_STORAGE = 8 };
enum { RENDER_NONE, RENDER_DRAW, RENDER_FORMAT, RENDER_AS_IS };
#define SHARED(first) {first, 0, 0xc0, 0x46000000}
static const u32 id_unknown[4] = SHARED(0), id_moniker[4] = SHARED(0xf), id_file[4] = SHARED(0x10b),
                 id_storage[4] = SHARED(0x10a), id_data[4] = SHARED(0x10e), id_object[4] = SHARED(0x112),
                 id_link[4] = SHARED(0x11d), id_cache[4] = SHARED(0x11e), class_link[4] = SHARED(0x300);

#define METHOD(object, index, ...) ((u32 (*)(void *, ##__VA_ARGS__))(*(void *const *const *)(object))[index])
static int bad(u32 hr) { return (int)hr < 0; }
static void drop(void *o) { if (o) METHOD(o, 2)(o); }
static void *query(void *o, const u32 *id) {
    void *out = NULL;
    return !bad(METHOD(o, 0, const void *, void **)(o, id, &out)) ? out : NULL;
}

// Tells the object its site and the name the container has for it. Most
// objects want the site after their data, some say that they need it first.
static int wants_site_first(void *object) {
    void *ole = query(object, id_object);
    u32 status = 0;
    if (!ole) return 0;
    if (bad(METHOD(ole, 22, u32, u32 *)(ole, 1, &status))) status = 0;
    drop(ole);
    return (status & 0x20000) != 0; // OLEMISC_SETCLIENTSITEFIRST
}
static u32 set_site(void *object, void *site) {
    void *ole = query(object, id_object);
    if (!ole) return 0;
    u32 hr = METHOD(ole, 3, void *)(ole, site);
    drop(ole);
    return hr;
}
static void set_name(void *object, void *site) {
    enum { ONLY_IF_THERE = 1, RELATIVE = 2 };
    void *name = NULL, *ole = query(object, id_object);
    if (ole && !bad(METHOD(site, 4, u32, u32, void **)(site, ONLY_IF_THERE, RELATIVE, &name)) && name) {
        METHOD(ole, 7, u32, void *)(ole, RELATIVE, name);
        drop(name);
    }
    drop(ole);
}
// Gives the object its storage, `slot` is InitNew or Load of IPersistStorage.
static u32 give_storage(void *object, void *storage, u32 slot) {
    void *persist = query(object, id_storage);
    if (!persist) return NO_INTERFACE;
    u32 hr = METHOD(persist, slot, void *)(persist, storage);
    drop(persist);
    return hr;
}
static u32 settle(void *object, void *site, void *storage, u32 slot) {
    int first = site && wants_site_first(object);
    u32 hr = first ? set_site(object, site) : 0;
    if (!bad(hr) && storage) hr = give_storage(object, storage, slot);
    if (!bad(hr) && site && !first) hr = set_site(object, site);
    if (!bad(hr) && site && slot == 6) set_name(object, site);
    return bad(hr) ? hr : 0;
}

typedef struct {
    u32 render, formats;
    const u32 *when;
    const Format *format;
    void *sink;
    u32 *cookies;
} Wanted;
// What the container wants to draw goes into the object's cache. An object
// without a cache draws by itself.
static u32 prepare(void *object, const Wanted *w) {
    if (w->render != RENDER_DRAW && w->render != RENDER_FORMAT) return 0;
    u32 hr = OleRun(object);
    void *cache = bad(hr) ? NULL : query(object, id_cache), *data = w->sink && !bad(hr) ? query(object, id_data) : NULL;
    static const Format picture = {0, NULL, 1, -1, 0};
    u32 count = w->format ? w->formats : 1;
    for (u32 i = 0; i < count && !bad(hr); ++i) {
        const Format *format = w->format ? w->format + i : &picture;
        u32 when = w->when ? w->when[i] : 2, cookie = 0; // ADVF_PRIMEFIRST
        if (cache) hr = METHOD(cache, 3, const Format *, u32, u32 *)(cache, format, when, &cookie);
        if (data && !bad(hr))
            hr = METHOD(data, 9, const Format *, u32, void *, u32 *)(data, format, when, w->sink,
                                                                     w->cookies ? w->cookies + i : &cookie);
    }
    drop(data);
    drop(cache);
    return bad(hr) ? hr : 0;
}
static u32 make(const void *class_id, const void *iid, void *source, const Wanted *w, void *site, void *storage,
                void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!class_id || !iid || !storage || w->render > RENDER_AS_IS || (w->render == RENDER_FORMAT && !w->format))
        return BAD_ARG;
    void *object = NULL;
    u32 hr = CoCreateInstance(class_id, NULL, IN_PROCESS, id_unknown, &object);
    if (bad(hr)) return hr;
    hr = settle(object, site, storage, 5);
    if (!bad(hr) && source) {
        void *link = query(object, id_link);
        hr = link ? METHOD(link, 5, void *, const void *)(link, source, NULL) : NO_INTERFACE;
        drop(link);
    }
    if (!bad(hr)) hr = prepare(object, w);
    if (!bad(hr)) hr = METHOD(object, 0, const void *, void **)(object, iid, out);
    if (bad(hr)) *out = NULL;
    drop(object);
    return hr;
}

u32 WIN(OleCreate, 28) OleCreate(const void *class_id, const void *iid, u32 render, const Format *format, void *site,
                                 void *storage, void **out) {
    Wanted w = {render, 1, NULL, format, NULL, NULL};
    return make(class_id, iid, NULL, &w, site, storage, out);
}
u32 WIN(OleCreateEx, 48) OleCreateEx(const void *class_id, const void *iid, u32 flags, u32 render, u32 formats,
                                     const u32 *when, const Format *format, void *sink, u32 *cookies, void *site,
                                     void *storage, void **out) {
    if (flags & ~1u) return BAD_ARG; // OLECREATE_LEAVERUNNING, nothing is stopped here anyway
    Wanted w = {render, formats, when, formats ? format : NULL, sink, cookies};
    return make(class_id, iid, NULL, &w, site, storage, out);
}
u32 WIN(OleCreateLink, 28) OleCreateLink(void *source, const void *iid, u32 render, const Format *format, void *site,
                                         void *storage, void **out) {
    Wanted w = {render, 1, NULL, format, NULL, NULL};
    if (out && !source) return *out = NULL, BAD_ARG;
    return make(class_link, iid, source, &w, site, storage, out);
}
u32 WIN(OleCreateLinkEx, 48) OleCreateLinkEx(void *source, const void *iid, u32 flags, u32 render, u32 formats,
                                             const u32 *when, const Format *format, void *sink, u32 *cookies,
                                             void *site, void *storage, void **out) {
    Wanted w = {render, formats, when, formats ? format : NULL, sink, cookies};
    if (out && (!source || (flags & ~1u))) return *out = NULL, BAD_ARG;
    return make(class_link, iid, source, &w, site, storage, out);
}

u32 WIN(OleLoad, 16) OleLoad(void *storage, const void *iid, void *site, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!storage || !iid) return BAD_ARG;
    u32 class_id[4];
    void *object = NULL;
    u32 hr = ReadClassStg(storage, class_id);
    if (!bad(hr)) hr = CoCreateInstance(class_id, NULL, IN_PROCESS, iid, &object);
    if (bad(hr)) return hr;
    hr = settle(object, site, storage, 6);
    if (bad(hr)) drop(object);
    else *out = object;
    return hr;
}
// The caller ends the saving with SaveCompleted, also after an error.
u32 WIN(OleSave, 12) OleSave(void *persist, void *storage, int same) {
    if (!persist || !storage) return POINTER;
    u32 class_id[4], hr = METHOD(persist, 3, void *)(persist, class_id);
    if (!bad(hr)) hr = WriteClassStg(storage, class_id);
    if (!bad(hr)) hr = METHOD(persist, 7, void *, int)(persist, storage, same);
    if (!bad(hr)) hr = METHOD(storage, 9, u32)(storage, 0);
    return hr;
}

// ---- from a data object, that is the clipboard or something dragged ----
// The formats whose data is a storage with the object in it.
static u32 fetch_storage(void *data, void *storage) {
    static const u16 *const names[] = {L"Embed Source", L"Embedded Object"};
    u32 hr = NO_FORMAT;
    for (int i = 0; i < 2 && bad(hr); ++i) {
        const Format format = {(u16)RegisterClipboardFormatW(names[i]), NULL, 1, -1, ON_STORAGE};
        Medium medium = {ON_STORAGE, storage, NULL};
        hr = METHOD(data, 4, const Format *, Medium *)(data, &format, &medium);
        if (!bad(hr)) break;
        medium = (Medium){0, NULL, NULL};
        hr = METHOD(data, 3, const Format *, Medium *)(data, &format, &medium);
        if (bad(hr)) continue;
        hr = medium.medium == ON_STORAGE && medium.data
                 ? METHOD(medium.data, 7, u32, const void *, void *, void *)(medium.data, 0, NULL, NULL, storage)
                 : NO_FORMAT;
        ReleaseStgMedium(&medium);
    }
    return hr;
}
static u32 finish(void *object, const void *iid, const Wanted *w, u32 hr, void **out) {
    if (!bad(hr)) hr = prepare(object, w);
    if (!bad(hr)) hr = METHOD(object, 0, const void *, void **)(object, iid, out);
    if (bad(hr)) *out = NULL;
    drop(object);
    return hr;
}
u32 WIN(OleCreateFromData, 28) OleCreateFromData(void *data, const void *iid, u32 render, const Format *format,
                                                 void *site, void *storage, void **out) {
    Wanted w = {render, 1, NULL, format, NULL, NULL};
    if (!out) return POINTER;
    *out = NULL;
    if (!data || !iid || !storage || render > RENDER_AS_IS || (render == RENDER_FORMAT && !format)) return BAD_ARG;
    void *object = NULL;
    u32 hr = fetch_storage(data, storage);
    if (!bad(hr)) hr = OleLoad(storage, id_unknown, site, &object);
    return bad(hr) ? hr : finish(object, iid, &w, hr, out);
}
u32 WIN(OleCreateFromFile, 32) OleCreateFromFile(const void *ignored, const u16 *file, const void *iid, u32 render,
                                                 const Format *format, void *site, void *storage, void **out) {
    Wanted w = {render, 1, NULL, format, NULL, NULL};
    (void)ignored; // always CLSID_NULL, the file says what it is
    if (!out) return POINTER;
    *out = NULL;
    if (!file || !iid || !storage || render > RENDER_AS_IS || (render == RENDER_FORMAT && !format)) return BAD_ARG;
    u32 class_id[4];
    void *object = NULL;
    u32 hr = GetClassFile(file, class_id);
    if (!bad(hr)) hr = CoCreateInstance(class_id, NULL, IN_PROCESS, id_unknown, &object);
    if (bad(hr)) return hr;
    void *loader = query(object, id_file), *persist = query(object, id_storage);
    hr = loader && persist ? METHOD(loader, 5, const u16 *, u32)(loader, file, 0) : NO_INTERFACE;
    if (!bad(hr)) {
        hr = OleSave(persist, storage, 0);
        u32 done = METHOD(persist, 8, void *)(persist, storage);
        if (!bad(hr)) hr = done;
    }
    drop(persist);
    drop(loader);
    if (!bad(hr)) hr = settle(object, site, NULL, 6);
    return finish(object, iid, &w, hr, out);
}
u32 WIN(OleCreateLinkToFile, 28) OleCreateLinkToFile(const u16 *file, const void *iid, u32 render, const Format *format,
                                                     void *site, void *storage, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!file || !iid || !storage) return BAD_ARG;
    void *name = NULL;
    u32 hr = CreateFileMoniker(file, &name);
    if (!bad(hr)) hr = OleCreateLink(name, iid, render, format, site, storage, out);
    drop(name);
    return hr;
}
u32 WIN(OleCreateLinkFromData, 28) OleCreateLinkFromData(void *data, const void *iid, u32 render, const Format *format,
                                                         void *site, void *storage, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!data || !iid || !storage) return BAD_ARG;
    const Format source = {(u16)RegisterClipboardFormatW(L"Link Source"), NULL, 1, -1, ON_STREAM};
    Medium medium = {0, NULL, NULL};
    void *name = NULL;
    u32 hr = METHOD(data, 3, const Format *, Medium *)(data, &source, &medium);
    if (bad(hr)) return hr;
    hr = medium.medium == ON_STREAM && medium.data
             ? METHOD(medium.data, 5, int64_t, u32, uint64_t *)(medium.data, 0, 0, NULL) : NO_FORMAT;
    if (!bad(hr)) hr = OleLoadFromStream(medium.data, id_moniker, &name);
    ReleaseStgMedium(&medium);
    if (!bad(hr)) hr = name ? OleCreateLink(name, iid, render, format, site, storage, out) : NO_FORMAT;
    drop(name);
    return hr;
}
