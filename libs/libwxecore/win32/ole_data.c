// SPDX-License-Identifier: MIT
// Questions around OLE objects: what a data object can become, which class a
// file belongs to, objects by name, and the keys of an active object.
#include "dispatcher.h"
typedef struct { u16 clipboard; void *device; u32 aspect; int32_t index; u32 medium; } Format;
typedef struct { uint8_t flags, padding; u16 key, command; } Accelerator;
typedef struct { uintptr_t window; u32 message; uintptr_t w, l; u32 time; int x, y; } Message;
typedef struct { u32 bytes; int documents; uintptr_t window, keys; u32 count; } FrameInfo;
_Static_assert(sizeof(Accelerator) == 6, "ACCEL layout");

u32 RegisterClipboardFormatW(const u16 *);
u32 CreateBindCtx(u32, void **);
u32 MkParseDisplayName(void *, const u16 *, u32 *, void **);
u32 StgOpenStorage(const u16 *, void *, u32, void *, u32, void **);
u32 ReadClassStg(void *, void *);
u32 CLSIDFromProgID(const u16 *, void *);
long RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
long RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
long RegCloseKey(uintptr_t);
u32 GetFileAttributesW(const u16 *);
void GetSystemTimeAsFileTime(int64_t *);
int CopyAcceleratorTableW(uintptr_t, Accelerator *, int);
int16_t GetKeyState(int);

enum { FALSE_RESULT = 1, STATIC = 0x40001, NOT_DONE = 0x80004001, POINTER = 0x80004003, BAD_ARG = 0x80070057,
       BAD_EXTENSION = 0x800401e6, NO_FILE = 0x800401ea };
#define METHOD(object, index, ...) ((u32 (*)(void *, ##__VA_ARGS__))(*(void *const *const *)(object))[index])
static int bad(u32 hr) { return (int)hr < 0; }
static void drop(void *o) { if (o) METHOD(o, 2)(o); }

// ---- data objects ----
static int offers(void *data, u32 clipboard, u32 media) {
    const Format format = {(u16)clipboard, NULL, 1, -1, media};
    return !METHOD(data, 5, const Format *)(data, &format);
}
static int offers_name(void *data, const u16 *name, u32 media) {
    return offers(data, RegisterClipboardFormatW(name), media);
}
enum { MEMORY = 1, STREAM = 4, STORAGE = 8, BITMAP = 16, PICTURE = 32, ENHANCED = 64 };
u32 WIN(OleQueryCreateFromData, 4) OleQueryCreateFromData(void *data) {
    if (!data) return BAD_ARG;
    if (offers_name(data, L"Embedded Object", STORAGE) || offers_name(data, L"Embed Source", STORAGE) ||
        offers_name(data, L"FileNameW", MEMORY) || offers_name(data, L"FileName", MEMORY)) return 0;
    // A picture without anything behind it: CF_METAFILEPICT, CF_ENHMETAFILE, CF_DIB, CF_BITMAP.
    return offers(data, 3, PICTURE) || offers(data, 14, ENHANCED) || offers(data, 8, MEMORY) || offers(data, 2, BITMAP)
               ? STATIC : FALSE_RESULT;
}
u32 WIN(OleQueryLinkFromData, 4) OleQueryLinkFromData(void *data) {
    if (!data) return BAD_ARG;
    return offers_name(data, L"Link Source", STREAM) || offers_name(data, L"FileNameW", MEMORY) ||
           offers_name(data, L"FileName", MEMORY) ? 0 : FALSE_RESULT;
}

// ---- names ----
u32 WIN(BindMoniker, 16) BindMoniker(void *name, u32 options, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!name || options || !iid) return BAD_ARG;
    void *context = NULL;
    u32 hr = CreateBindCtx(0, &context);
    if (!bad(hr)) hr = METHOD(name, 8, void *, void *, const void *, void **)(name, context, NULL, iid, out);
    drop(context);
    return hr;
}
u32 WIN(CoGetObject, 16) CoGetObject(const u16 *text, void *options, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!text || !iid) return BAD_ARG;
    void *context = NULL, *name = NULL;
    u32 used, hr = CreateBindCtx(0, &context);
    if (!bad(hr) && options) hr = METHOD(context, 6, void *)(context, options);
    if (!bad(hr)) hr = MkParseDisplayName(context, text, &used, &name);
    if (!bad(hr)) hr = METHOD(name, 8, void *, void *, const void *, void **)(name, context, NULL, iid, out);
    drop(name);
    drop(context);
    return hr;
}
// The class in the file itself counts, then the one registered for its extension.
u32 WIN(GetClassFile, 8) GetClassFile(const u16 *path, void *class_id) {
    static const u32 none[4];
    if (!path || !class_id) return POINTER;
    __builtin_memset(class_id, 0, 16);
    if (GetFileAttributesW(path) == ~0u) return NO_FILE;
    void *storage = NULL;
    if (!bad(StgOpenStorage(path, NULL, 0x20, NULL, 0, &storage)) && storage) { // STGM_SHARE_DENY_WRITE
        u32 hr = ReadClassStg(storage, class_id);
        drop(storage);
        if (!bad(hr) && __builtin_memcmp(class_id, none, 16)) return 0;
        __builtin_memset(class_id, 0, 16);
    }
    const u16 *extension = NULL;
    for (const u16 *p = path; *p; ++p) extension = *p == '.' ? p : *p == '\\' || *p == '/' ? NULL : extension;
    uintptr_t key;
    u16 program[128];
    u32 type, bytes = sizeof program - 2;
    if (!extension || RegOpenKeyExW(0x80000000u, extension, 0, 0x20019, &key)) return BAD_EXTENSION;
    long error = RegQueryValueExW(key, NULL, NULL, &type, program, &bytes);
    RegCloseKey(key);
    if (error || type != 1) return BAD_EXTENSION;
    program[bytes / 2] = 0;
    return bad(CLSIDFromProgID(program, class_id)) ? BAD_EXTENSION : 0;
}

// ---- keys ----
static int held(int key) { return GetKeyState(key) < 0; }
int WIN(IsAccelerator, 16) IsAccelerator(uintptr_t keys, int count, const Message *m, u16 *command) {
    enum { DOWN = 0x100, CHARACTER = 0x102, ALT_DOWN = 0x104, ALT_CHARACTER = 0x106 };
    enum { VIRTUAL = 1, SHIFT = 4, CONTROL = 8, ALT = 16 };
    if (command) *command = 0;
    if (!m || !keys || count < 1) return 0;
    int down = m->message == DOWN || m->message == ALT_DOWN;
    if (!down && m->message != CHARACTER && m->message != ALT_CHARACTER) return 0;
    Accelerator table[128];
    int n = CopyAcceleratorTableW(keys, table, 128);
    for (int i = 0; i < n && i < count; ++i) {
        const Accelerator *a = table + i;
        if (a->key != (u16)m->w || !!(a->flags & VIRTUAL) != down) continue;
        int alt = down ? held(0x12) : m->message == ALT_CHARACTER;
        if (!!(a->flags & ALT) != alt) continue;
        if (down && (!!(a->flags & SHIFT) != held(0x10) || !!(a->flags & CONTROL) != held(0x11))) continue;
        if (command) *command = a->command;
        return 1;
    }
    return 0;
}
// An active object leaves the keys of its container's menu to the container.
u32 WIN(OleTranslateAccelerator, 12) OleTranslateAccelerator(void *frame, const FrameInfo *info, const Message *m) {
    u16 command;
    if (!frame || !info || !m) return BAD_ARG;
    return IsAccelerator(info->keys, (int)info->count, m, &command)
               ? METHOD(frame, 14, const Message *, u32)(frame, m, command) : FALSE_RESULT;
}

// ---- small ones ----
u32 WIN(CoFileTimeNow, 4) CoFileTimeNow(int64_t *time) {
    if (!time) return BAD_ARG;
    GetSystemTimeAsFileTime(time);
    return 0;
}
int WIN(CoIsOle1Class, 4) CoIsOle1Class(const void *class_id) { return (void)class_id, 0; }
u32 WIN(CoMarshalHresult, 8) CoMarshalHresult(void *stream, u32 value) {
    return stream ? METHOD(stream, 4, const void *, u32, u32 *)(stream, &value, 4, NULL) : BAD_ARG;
}
u32 WIN(CoUnmarshalHresult, 8) CoUnmarshalHresult(void *stream, u32 *value) {
    u32 got = 0;
    if (!stream || !value) return BAD_ARG;
    u32 hr = METHOD(stream, 3, void *, u32, u32 *)(stream, value, 4, &got);
    return bad(hr) ? hr : got == 4 ? 0 : 0x8003001e; // STG_E_READFAULT
}

// ---- what WXE does not have ----
// The handler that stands in for a server of its own, its cache of pictures
// and the shared menu of an active object. They fail in the documented way.
u32 WIN(OleCreateDefaultHandler, 16) OleCreateDefaultHandler(const void *class_id, void *outer, const void *iid, void **out) {
    (void)class_id, (void)outer, (void)iid;
    return out ? *out = NULL, NOT_DONE : POINTER;
}
u32 WIN(OleCreateEmbeddingHelper, 24)
OleCreateEmbeddingHelper(const void *class_id, void *outer, u32 flags, void *factory, const void *iid, void **out) {
    (void)class_id, (void)outer, (void)flags, (void)factory, (void)iid;
    return out ? *out = NULL, NOT_DONE : POINTER;
}
u32 WIN(CreateDataCache, 16) CreateDataCache(void *outer, const void *class_id, const void *iid, void **out) {
    (void)outer, (void)class_id, (void)iid;
    return out ? *out = NULL, NOT_DONE : POINTER;
}
uintptr_t WIN(OleCreateMenuDescriptor, 8) OleCreateMenuDescriptor(uintptr_t menu, const void *widths) {
    return (void)menu, (void)widths, 0;
}
u32 WIN(OleSetMenuDescriptor, 20)
OleSetMenuDescriptor(uintptr_t menu, uintptr_t frame, uintptr_t active, void *in_place_frame, void *object) {
    (void)frame, (void)active, (void)in_place_frame, (void)object;
    return menu ? BAD_ARG : 0; // none exists, removing is always possible
}
u32 WIN(OleDestroyMenuDescriptor, 4) OleDestroyMenuDescriptor(uintptr_t menu) { return menu ? BAD_ARG : 0; }
uintptr_t WIN(OleGetIconOfClass, 12) OleGetIconOfClass(const void *class_id, u16 *label, int use_type) {
    return (void)class_id, (void)label, (void)use_type, 0;
}
uintptr_t WIN(OleMetafilePictFromIconAndLabel, 16)
OleMetafilePictFromIconAndLabel(uintptr_t icon, u16 *label, u16 *file, u32 index) {
    return (void)icon, (void)label, (void)file, (void)index, 0;
}
u32 WIN(CreateGenericComposite, 12) CreateGenericComposite(void *first, void *rest, void **out) {
    (void)first, (void)rest;
    return out ? *out = NULL, NOT_DONE : POINTER;
}
u32 WIN(OleRegEnumFormatEtc, 12) OleRegEnumFormatEtc(const void *class_id, u32 direction, void **out) {
    (void)class_id, (void)direction;
    return out ? *out = NULL, NOT_DONE : POINTER;
}
