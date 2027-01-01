// SPDX-License-Identifier: MIT
// OLE clipboard for PE32 and PE32+. The local data object can supply its
// formats directly. For readers outside it, render HGLOBALs on publication.
#include "dispatcher.h"
typedef uint8_t u8;
typedef uintptr_t Handle;
typedef struct { const uintptr_t *vt; } Object;
void *malloc(size_t);
void free(void *);
void *__stdcall GlobalAlloc(u32, size_t);
void *__stdcall GlobalLock(void *);
int __stdcall GlobalUnlock(void *);

typedef struct { u16 clipboard; void *device; u32 aspect; int32_t index; u32 medium; } Format;
typedef struct { u32 kind; void *memory; Object *owner; } Medium;
typedef struct { const void *const *vt; u32 refs, count, at; Format list[32]; } Formats;
_Static_assert(sizeof(Format) == (sizeof(void *) == 4 ? 20 : 32), "FORMATETC");
_Static_assert(sizeof(Medium) == 3 * sizeof(void *), "STGMEDIUM");
void __stdcall ReleaseStgMedium(Medium *);
void __stdcall CoTaskMemFree(void *);
size_t __stdcall GlobalSize(void *);
void *__stdcall GlobalFree(void *);
int __stdcall OpenClipboard(Handle);
int __stdcall CloseClipboard(void);
int __stdcall EmptyClipboard(void);
Handle __stdcall SetClipboardData(u32, void *);
Handle __stdcall GetClipboardData(u32);
u32 __stdcall EnumClipboardFormats(u32);
int __stdcall IsClipboardFormatAvailable(u32);
u32 __stdcall GetClipboardSequenceNumber(void);
Handle __stdcall CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, Handle, Handle, Handle, void *);
int __stdcall DestroyWindow(Handle);
Handle __stdcall CopyImage(Handle, u32, int, int, u32);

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
    } else if (copy) {
        GlobalFree(copy);
        copy = NULL;
    }
    GlobalUnlock(from);
    return copy;
}
WIN(OleDuplicateData, 12) void *OleDuplicateData(void *data, u16 format, u32 flags) {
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

// A publication owns one COM reference. Pin this small wrapper while
// obtaining a caller's reference: AddRef and Release can reenter OLE.
typedef struct { Object *data; u32 sequence, refs; } Publication;
static Publication *published;
static char publishing;
static void lock_publication(void) {
    while (__atomic_test_and_set(&publishing, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
}
static void unlock_publication(void) { __atomic_clear(&publishing, __ATOMIC_RELEASE); }
static void retain(Object *o) { ((u32 (__stdcall *)(void *))o->vt[1])(o); }
static void drop(Object *o) { ((u32 (__stdcall *)(void *))o->vt[2])(o); }
static void unpin(Publication *p) {
    if (p && !__atomic_sub_fetch(&p->refs, 1, __ATOMIC_ACQ_REL)) {
        drop(p->data);
        free(p);
    }
}
static Publication *replace_publication(Publication *next) {
    lock_publication();
    Publication *old = published;
    published = next;
    unlock_publication();
    return old;
}
static Publication *current_publication(void) {
    lock_publication();
    Publication *p = published;
    if (p) __atomic_add_fetch(&p->refs, 1, __ATOMIC_RELAXED);
    unlock_publication();
    if (p && p->sequence != GetClipboardSequenceNumber()) {
        unpin(p);
        return NULL;
    }
    return p;
}

// Render before opening the clipboard. A failed provider leaves the previous
// selection intact, and no application callback runs under the clipboard lock.
typedef struct { u16 format; void *memory; } Rendered;
enum { CAPACITY = 32 }; // clipboard64.h
static u32 render(Object *data, const Format *f, Rendered *out) {
    if (!(f->medium & 1)) return 0x80040069; // DV_E_TYMED
    if (f->aspect != 1) return 0x8004006b; // DV_E_DVASPECT
    Medium m = {0};
    Format want = {f->clipboard, NULL, 1, -1, 1};
    u32 hr = ((u32 (__stdcall *)(void *, const Format *, Medium *))data->vt[3])(data, &want, &m);
    if (hr >> 31) return hr;
    if (hr) hr = 0x800401d3; // CLIPBRD_E_BAD_DATA
    else if (m.kind != 1 || !m.memory) hr = 0x80040069;
    else {
        out->format = f->clipboard;
        out->memory = copy_memory(m.memory, 0);
        hr = out->memory ? 0 : 0x8007000e;
    }
    ReleaseStgMedium(&m);
    return hr;
}
static u32 collect(Object *data, Rendered *items, u32 *count) {
    Object *formats = NULL;
    u32 hr = ((u32 (__stdcall *)(void *, u32, Object **))data->vt[8])(data, 1, &formats);
    if (hr >> 31 || !formats) return hr >> 31 ? hr : 0x80004005;
    for (;;) {
        Format f = {0};
        u32 got = 0;
        hr = ((u32 (__stdcall *)(void *, u32, Format *, u32 *))formats->vt[3])(formats, 1, &f, &got);
        if (hr == 1 && !got) {
            hr = *count ? 0 : 0x80040064; // DV_E_FORMATETC
            break;
        }
        if (hr >> 31) break;
        if (hr || got != 1) hr = 0x80004005;
        else if (*count == CAPACITY) hr = 0x800401d2; // CLIPBRD_E_CANT_SET
        else hr = render(data, &f, &items[*count]);
        CoTaskMemFree(f.device);
        if (hr) break;
        ++*count;
    }
    drop(formats);
    return hr;
}
u32 WIN(OleSetClipboard, 4) OleSetClipboard(Object *data) {
    Rendered items[CAPACITY];
    u32 count = 0, hr = 0;
    Publication *next = NULL, *old = NULL;
    if (data) {
        next = malloc(sizeof *next);
        if (!next) return 0x8007000e;
        retain(data);
        *next = (Publication){data, 0, 1};
        hr = collect(data, items, &count);
        if (hr) goto done;
    }
    Handle window = CreateWindowExW(0, L"STATIC", NULL, 0, 0, 0, 0, 0, (Handle)-3, 0, 0, NULL);
    if (!window || !OpenClipboard(window)) hr = 0x800401d0; // CLIPBRD_E_CANT_OPEN
    else {
        if (!EmptyClipboard()) hr = 0x800401d1;
        else {
            for (u32 i = 0; i < count; ++i) {
                if (!SetClipboardData(items[i].format, items[i].memory)) {
                    hr = 0x800401d2; // CLIPBRD_E_CANT_SET
                    EmptyClipboard(); // discard a partial set
                    break;
                }
                items[i].memory = NULL; // now owned by USER32
            }
            // Install the sequence and object together while still the only
            // writer. CloseClipboard preserves the sequence across export.
            if (!hr && next) next->sequence = GetClipboardSequenceNumber();
            old = replace_publication(hr ? NULL : next);
            if (!hr) next = NULL;
        }
        if (!CloseClipboard() && !hr) hr = 0x800401d4; // CLIPBRD_E_CANT_CLOSE
    }
    if (window) DestroyWindow(window);
done:
    for (u32 i = 0; i < count; ++i)
        if (items[i].memory) GlobalFree(items[i].memory);
    unpin(old);
    unpin(next);
    return hr;
}
u32 WIN(OleIsCurrentClipboard, 4) OleIsCurrentClipboard(Object *data) {
    Publication *p = current_publication();
    u32 other = !p || p->data != data;
    unpin(p);
    return other;
}
u32 WIN(OleFlushClipboard, 0) OleFlushClipboard(void) {
    // All formats of a published object have already been copied.
    unpin(replace_publication(NULL));
    return 0;
}
u32 WIN(OleGetClipboard, 4) OleGetClipboard(void **out) {
    if (!out) return 0x80070057;
    Publication *p = current_publication();
    if (p) {
        retain(p->data);
        *out = p->data;
        unpin(p);
    } else *out = &clipboard_object;
    return 0;
}
#ifdef _M_X64
// Dragging between windows does not exist yet, so every attempt is cancelled.
__declspec(dllexport) u32 DoDragDrop(void *data, void *source, u32 allowed, u32 *effect) {
    (void)allowed;
    if (!data || !source || !effect) return 0x80070057;
    *effect = 0;
    return 0x40101; // DRAGDROP_S_CANCEL
}
__declspec(dllexport) u32 CoGetCallerTID(u32 *out) {
    if (out) *out = 0;
    return out ? 0x80010117 : 0x80070057; // RPC_E_CALL_COMPLETE
}
__declspec(dllexport) void CoFreeUnusedLibraries(void) {} // Libraries stay until the end of the process.
#endif
