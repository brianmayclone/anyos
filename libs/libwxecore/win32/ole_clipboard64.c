// SPDX-License-Identifier: MIT
// PE32+: the clipboard as a data object, dragging and structured storage.
#include "calls64.h"

typedef struct { u16 clipboard; void *device; u32 aspect; int32_t index; u32 medium; } Format;
typedef struct { u32 kind; void *memory; Object *owner; } Medium;
typedef struct { const void *const *vt; u32 refs, count, at; Format list[32]; } Formats;
void ReleaseStgMedium(Medium *);
void CoTaskMemFree(void *);
size_t GlobalSize(void *);
void *GlobalFree(void *);
int OpenClipboard(Handle);
int CloseClipboard(void);
int EmptyClipboard(void);
Handle SetClipboardData(u32, void *);
Handle GetClipboardData(u32);
u32 EnumClipboardFormats(u32);
int IsClipboardFormatAvailable(u32);
u32 GetClipboardSequenceNumber(void);
Handle CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, Handle, Handle, Handle, void *);
int DestroyWindow(Handle);
Handle CopyImage(Handle, u32, int, int, u32);

static int same_id(const u32 *a, u32 first) {
    return a && a[0] == first && !a[1] && a[2] == 0xc0 && a[3] == 0x46000000;
}
static void *copy_memory(void *from, u32 flags) {
    size_t n = GlobalSize(from);
    u8 *in = n ? GlobalLock(from) : NULL;
    if (!in) return NULL;
    void *copy = GlobalAlloc(flags ? flags : 2, n);
    u8 *to = copy ? GlobalLock(copy) : NULL;
    if (to) {
        for (size_t i = 0; i < n; ++i) to[i] = in[i];
        GlobalUnlock(copy);
    }
    GlobalUnlock(from);
    return copy;
}
EXPORT void *OleDuplicateData(void *data, u16 format, u32 flags) {
    if (!data) return NULL;
    if (format == 2) return (void *)CopyImage((Handle)data, 0, 0, 0, 0); // CF_BITMAP
    if (format == 3 || format == 9 || format == 14) return NULL; // metafiles and palettes
    return copy_memory(data, flags);
}

static u32 __stdcall fm_query(Formats *f, const u32 *iid, void **out) {
    if (!out) return 0x80004003;
    *out = NULL;
    if (!same_id(iid, 0) && !same_id(iid, 0x103)) return 0x80004002;
    __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED);
    *out = f;
    return 0;
}
static u32 __stdcall fm_add(Formats *f) { return __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall fm_release(Formats *f) {
    u32 refs = __atomic_sub_fetch(&f->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(f);
    return refs;
}
static u32 __stdcall fm_next(Formats *f, u32 n, Format *out, u32 *done) {
    u32 i = 0;
    if (!out || (!done && n != 1)) return 0x80070057;
    for (; i < n && f->at < f->count; ++i) out[i] = f->list[f->at++];
    if (done) *done = i;
    return i != n;
}
static u32 __stdcall fm_skip(Formats *f, u32 n) {
    u32 left = f->count - f->at;
    f->at += n < left ? n : left;
    return n > left;
}
static u32 __stdcall fm_reset(Formats *f) {
    f->at = 0;
    return 0;
}
static u32 __stdcall fm_clone(Formats *f, void **out) {
    if (!out) return 0x80004003;
    Formats *copy = *out = malloc(sizeof *copy);
    if (!copy) return 0x8007000e;
    *copy = *f;
    copy->refs = 1;
    return 0;
}
static const void *const format_methods[] = {fm_query, fm_add, fm_release, fm_next, fm_skip, fm_reset, fm_clone};

static u32 __stdcall cb_query(void *self, const u32 *iid, void **out) {
    if (!out) return 0x80004003;
    *out = same_id(iid, 0) || same_id(iid, 0x10e) ? self : NULL;
    return *out ? 0 : 0x80004002;
}
static u32 __stdcall cb_count(void *self) { return (void)self, 1; } // one static object without state
static u32 __stdcall cb_has(void *self, const Format *f) {
    (void)self;
    if (!f) return 0x80070057;
    if (f->aspect != 1 || f->index != -1) return 0x8004006b; // DV_E_DVASPECT
    if (!(f->medium & 1)) return 0x80040069;                 // DV_E_TYMED
    return IsClipboardFormatAvailable(f->clipboard) ? 0 : 0x80040064;
}
static u32 __stdcall cb_get(void *self, const Format *f, Medium *out) {
    if (!out) return 0x80070057;
    *out = (Medium){0};
    u32 hr = cb_has(self, f);
    if (hr) return hr;
    if (!OpenClipboard(0)) return 0x800401d0; // CLIPBRD_E_CANT_OPEN
    void *data = (void *)GetClipboardData(f->clipboard);
    void *copy = data ? copy_memory(data, 0) : NULL;
    CloseClipboard();
    if (!copy) return data ? 0x8007000e : 0x80040064;
    *out = (Medium){1, copy, NULL};
    return 0;
}
static u32 __stdcall cb_here(void *self, const Format *f, Medium *m) { return (void)self, (void)f, (void)m, 0x80004001; }
static u32 __stdcall cb_same(void *self, const Format *f, Format *out) {
    (void)self;
    if (!f || !out) return 0x80070057;
    *out = *f;
    out->device = NULL;
    return 0x40130; // DATA_S_SAMEFORMATETC
}
static u32 __stdcall cb_set(void *self, const Format *f, Medium *m, int own) {
    return (void)self, (void)f, (void)m, (void)own, 0x80004001;
}
static u32 __stdcall cb_formats(void *self, u32 way, void **out) {
    (void)self;
    if (!out) return 0x80004003;
    *out = NULL;
    if (way != 1) return 0x80004001;
    Formats *f = malloc(sizeof *f);
    if (!f) return 0x8007000e;
    *f = (Formats){.vt = format_methods, .refs = 1};
    if (!OpenClipboard(0)) {
        free(f);
        return 0x800401d0;
    }
    for (u32 id = 0; f->count < 32 && (id = EnumClipboardFormats(id));)
        f->list[f->count++] = (Format){(u16)id, NULL, 1, -1, 1};
    CloseClipboard();
    *out = f;
    return 0;
}
static u32 __stdcall cb_advise(void *self, const Format *f, u32 flags, void *sink, u32 *cookie) {
    (void)self, (void)f, (void)flags, (void)sink;
    if (cookie) *cookie = 0;
    return 0x80040003; // OLE_E_ADVISENOTSUPPORTED
}
static u32 __stdcall cb_unadvise(void *self, u32 cookie) { return (void)self, (void)cookie, 0x80040003; }
static u32 __stdcall cb_connections(void *self, void **out) {
    (void)self;
    if (out) *out = NULL;
    return 0x80040003;
}
static const void *const clipboard_methods[] = {cb_query, cb_count, cb_count, cb_get, cb_here, cb_has, cb_same,
                                                cb_set, cb_formats, cb_advise, cb_unadvise, cb_connections};
static const void *const *clipboard_object = clipboard_methods;

// The program's own object, as long as nobody changed the clipboard since.
static Object *published;
static u32 published_at;
static void drop(Object *o) {
    if (o) ((u32 (*)(void *))o->vt[2])(o);
}
static u32 publish_format(Object *data, const Format *f) {
    Medium m = {0};
    Format want = {f->clipboard, NULL, 1, -1, 1};
    if (!(f->medium & 1) || f->aspect != 1) return 0;
    if (((u32 (*)(void *, const Format *, Medium *))data->vt[3])(data, &want, &m)) return 0;
    void *copy = m.kind == 1 && m.memory ? copy_memory(m.memory, 0) : NULL;
    ReleaseStgMedium(&m);
    if (copy && !SetClipboardData(f->clipboard, copy)) GlobalFree(copy);
    return 0;
}
// All formats are rendered at once, as the clipboard has no delayed ones.
EXPORT u32 OleSetClipboard(Object *data) {
    Object *formats = NULL;
    if (data) {
        u32 hr = ((u32 (*)(void *, u32, Object **))data->vt[8])(data, 1, &formats);
        if (hr >> 31 || !formats) return hr >> 31 ? hr : 0x80004005;
    }
    Handle window = CreateWindowExW(0, L"STATIC", NULL, 0, 0, 0, 0, 0, (Handle)-3, 0, 0, NULL);
    if (!window || !OpenClipboard(window)) {
        if (window) DestroyWindow(window);
        drop(formats);
        return 0x800401d0;
    }
    int empty = EmptyClipboard();
    for (Format f; empty && formats;) {
        u32 got = 0;
        if (((u32 (*)(void *, u32, Format *, u32 *))formats->vt[3])(formats, 1, &f, &got) || got != 1) break;
        publish_format(data, &f);
        CoTaskMemFree(f.device);
    }
    drop(formats);
    CloseClipboard();
    DestroyWindow(window);
    if (!empty) return 0x800401d1; // CLIPBRD_E_CANT_EMPTY
    if (data) ((u32 (*)(void *))data->vt[1])(data);
    published_at = GetClipboardSequenceNumber();
    drop(__atomic_exchange_n(&published, data, __ATOMIC_ACQ_REL));
    return 0;
}
EXPORT u32 OleIsCurrentClipboard(Object *data) {
    return !data || data != published || published_at != GetClipboardSequenceNumber();
}
EXPORT u32 OleFlushClipboard(void) {
    drop(__atomic_exchange_n(&published, NULL, __ATOMIC_ACQ_REL));
    return 0;
}
EXPORT u32 OleGetClipboard(void **out) {
    if (!out) return 0x80070057;
    Object *mine = published;
    if (!OleIsCurrentClipboard(mine)) {
        ((u32 (*)(void *))mine->vt[1])(mine);
        *out = mine;
    } else *out = &clipboard_object;
    return 0;
}
// Dragging between windows does not exist yet, so every attempt is cancelled.
EXPORT u32 DoDragDrop(void *data, void *source, u32 allowed, u32 *effect) {
    (void)allowed;
    if (!data || !source || !effect) return 0x80070057;
    *effect = 0;
    return 0x40101; // DRAGDROP_S_CANCEL
}
EXPORT u32 CoGetCallerTID(u32 *out) {
    if (out) *out = 0;
    return out ? 0x80010117 : 0x80070057; // RPC_E_CALL_COMPLETE
}
EXPORT void CoFreeUnusedLibraries(void) {} // Libraries stay until the end of the process.
EXPORT u32 StgCreateDocfile(const u16 *path, u32 mode, u32 reserved, void **out) {
    (void)path, (void)mode;
    if (!out) return 0x80030009;
    *out = NULL;
    return reserved ? 0x80030057 : 0x80030001; // STG_E_INVALIDFUNCTION
}
