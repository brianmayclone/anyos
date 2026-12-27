// SPDX-License-Identifier: MIT
// The ShellLink class: IShellLinkW, IShellLinkA, IPersistFile and
// IPropertyStore over the file format of MS-SHLLINK, as the installer engine
// writes it too.
#include "dispatcher.h"
#include "link_properties.h"
#include "shell_link.h"
#define API __stdcall
extern void *malloc(size_t);
extern void free(void *);
DISPATCH_IMPORT uintptr_t API CreateFileW(const uint16_t *, uint32_t, uint32_t, const void *, uint32_t, uint32_t, uintptr_t);
DISPATCH_IMPORT int API WriteFile(uintptr_t, const void *, uint32_t, uint32_t *, void *);
DISPATCH_IMPORT int API ReadFile(uintptr_t, void *, uint32_t, uint32_t *, void *);
DISPATCH_IMPORT int API CloseHandle(uintptr_t);
DISPATCH_IMPORT uint32_t API GetLastError(void);
DISPATCH_IMPORT int API MultiByteToWideChar(uint32_t, uint32_t, const char *, int, uint16_t *, int);
DISPATCH_IMPORT int API WideCharToMultiByte(uint32_t, uint32_t, const uint16_t *, int, char *, int, const char *, int *);
DISPATCH_IMPORT uint32_t API ExpandEnvironmentStringsW(const uint16_t *, uint16_t *, uint32_t);
void *API CoTaskMemAlloc(size_t);

enum { INVALID_ARG = (int)0x80070057u, BAD_PTR = (int)0x80004003u, NOT_IMPL = (int)0x80004001u };
typedef LinkGuid Guid;
static int equal_id(const Guid *a, const Guid *b) { return !__builtin_memcmp(a, b, sizeof *a); }

static const Guid link_class = {{1,0x14,2,[8]=0xc0,[15]=0x46}};
static const Guid link_ansi = {{0xee,0x14,2,[8]=0xc0,[15]=0x46}};
static const Guid link_wide = {{0xf9,0x14,2,[8]=0xc0,[15]=0x46}};
static const Guid link_persist = {{0,0,0,0,0,0,0,0,[8]=0xc0,[15]=0x46}};
static const Guid link_file = {{0x0b,1,[8]=0xc0,[15]=0x46}};
static const Guid link_store_id = {{0xeb,0x8e,0x6d,0x88,0xf2,0x8c,0x46,0x44,0x8d,2,0xcd,0xba,0x1d,0xbd,0xcf,0x99}};
enum { LINK_DESCRIPTION, LINK_FOLDER, LINK_ARGUMENTS, LINK_ICON, LINK_PATH, LINK_TEXTS, LINK_UNITS = 1024 };
typedef struct {
    const void *const *wide, *const *ansi, *const *file, *const *store;
    uint32_t refs;
    int index, show, dirty;
    uint16_t hotkey, text[LINK_TEXTS][LINK_UNITS], name[LINK_UNITS];
    LinkProperties properties;
} ShellLink;
static const void *const link_wide_vt[21], *const link_ansi_vt[21], *const link_file_vt[9], *const link_store_vt[8];
// Every interface pointer names the word that holds its table.
static ShellLink *link_of(void *face) {
    const void *const *vt = *(const void *const **)face;
    unsigned at = vt == link_wide_vt ? 0 : vt == link_ansi_vt ? 1 : vt == link_file_vt ? 2 : 3;
    return (ShellLink *)((void **)face - at);
}
static uint32_t API link_add(void *face) {
    return __atomic_add_fetch(&link_of(face)->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API link_release(void *face) {
    ShellLink *l = link_of(face);
    uint32_t refs = __atomic_sub_fetch(&l->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        link_properties_clear(&l->properties);
        free(l);
    }
    return refs;
}
static uint32_t API link_query(void *face, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    ShellLink *l = link_of(face);
    if (equal_id(iid, &unknown) || equal_id(iid, &link_wide)) *out = &l->wide;
    else if (equal_id(iid, &link_ansi)) *out = &l->ansi;
    else if (equal_id(iid, &link_file) || equal_id(iid, &link_persist)) *out = &l->file;
    else if (equal_id(iid, &link_store_id)) *out = &l->store;
    else return 0x80004002u;
    link_add(face);
    return 0;
}

static uint32_t link_put(void *face, int which, const uint16_t *s) {
    ShellLink *l = link_of(face);
    uint32_t n = 0;
    if (!s) s = u"";
    while (s[n]) ++n;
    if (n >= LINK_UNITS) return INVALID_ARG;
    for (uint32_t i = 0; i <= n; ++i) l->text[which][i] = s[i];
    l->dirty = 1;
    return 0;
}
static uint32_t link_put_ansi(void *face, int which, const char *s) {
    uint16_t wide[LINK_UNITS];
    if (!s) return link_put(face, which, NULL);
    return MultiByteToWideChar(0, 0, s, -1, wide, LINK_UNITS) > 0 ? link_put(face, which, wide) : INVALID_ARG;
}
static uint32_t link_get(void *face, int which, uint16_t *out, int cap) {
    if (!out) return BAD_PTR;
    if (cap <= 0) return INVALID_ARG;
    const uint16_t *s = link_of(face)->text[which];
    int i = 0;
    for (; i < cap - 1 && s[i]; ++i) out[i] = s[i];
    out[i] = 0;
    return which == LINK_PATH && !*s; // S_FALSE without a path
}
static uint32_t link_get_ansi(void *face, int which, char *out, int cap) {
    if (!out) return BAD_PTR;
    if (cap <= 0) return INVALID_ARG;
    const uint16_t *s = link_of(face)->text[which];
    int n = WideCharToMultiByte(0, 0, s, -1, out, cap, NULL, NULL);
    if (!n) out[0] = 0;
    return !n ? INVALID_ARG : which == LINK_PATH && !*s;
}
#define LINK_TEXT(name, which) \
    static uint32_t API link_set_##name(void *f, const uint16_t *s) { return link_put(f, which, s); } \
    static uint32_t API link_get_##name(void *f, uint16_t *s, int n) { return link_get(f, which, s, n); } \
    static uint32_t API link_seta_##name(void *f, const char *s) { return link_put_ansi(f, which, s); } \
    static uint32_t API link_geta_##name(void *f, char *s, int n) { return link_get_ansi(f, which, s, n); }
LINK_TEXT(description, LINK_DESCRIPTION)
LINK_TEXT(folder, LINK_FOLDER)
LINK_TEXT(arguments, LINK_ARGUMENTS)
#undef LINK_TEXT
static uint32_t API link_get_path(void *f, uint16_t *s, int n, uint8_t *found, uint32_t flags) {
    (void)flags;
    for (int i = 0; found && i < 592; ++i) found[i] = 0; // WIN32_FIND_DATAW, target not looked up
    return link_get(f, LINK_PATH, s, n);
}
static uint32_t API link_geta_path(void *f, char *s, int n, uint8_t *found, uint32_t flags) {
    (void)flags;
    for (int i = 0; found && i < 320; ++i) found[i] = 0;
    return link_get_ansi(f, LINK_PATH, s, n);
}
static uint32_t API link_set_path(void *f, const uint16_t *s) { return s ? link_put(f, LINK_PATH, s) : INVALID_ARG; }
static uint32_t API link_seta_path(void *f, const char *s) { return s ? link_put_ansi(f, LINK_PATH, s) : INVALID_ARG; }
static uint32_t API link_get_icon(void *f, uint16_t *s, int n, int *index) {
    if (index) *index = link_of(f)->index;
    return link_get(f, LINK_ICON, s, n);
}
static uint32_t API link_geta_icon(void *f, char *s, int n, int *index) {
    if (index) *index = link_of(f)->index;
    return link_get_ansi(f, LINK_ICON, s, n);
}
static uint32_t API link_set_icon(void *f, const uint16_t *s, int index) {
    link_of(f)->index = index;
    return link_put(f, LINK_ICON, s);
}
static uint32_t API link_seta_icon(void *f, const char *s, int index) {
    link_of(f)->index = index;
    return link_put_ansi(f, LINK_ICON, s);
}
static uint32_t API link_get_key(void *f, uint16_t *key) { return key ? (*key = link_of(f)->hotkey, 0) : BAD_PTR; }
static uint32_t API link_set_key(void *f, uint32_t key) {
    link_of(f)->hotkey = (uint16_t)key;
    link_of(f)->dirty = 1;
    return 0;
}
static uint32_t API link_get_show(void *f, int *show) { return show ? (*show = link_of(f)->show, 0) : BAD_PTR; }
static uint32_t API link_set_show(void *f, int show) {
    link_of(f)->show = show;
    link_of(f)->dirty = 1;
    return 0;
}
// Links name their target by its path alone.
static uint32_t API link_get_list(void *f, void **list) {
    (void)f;
    if (!list) return BAD_PTR;
    *list = NULL;
    return NOT_IMPL;
}
static uint32_t API link_set_list(void *f, const void *list) { return (void)f, (void)list, NOT_IMPL; }
static uint32_t API link_relative(void *f, const void *path, uint32_t zero) { return (void)f, (void)path, (void)zero, 0; }
static uint32_t API link_resolve(void *f, uintptr_t hwnd, uint32_t flags) { return (void)f, (void)hwnd, (void)flags, 0; }

static uint32_t API link_count(void *f, uint32_t *n) { return n ? (*n = link_properties_count(&link_of(f)->properties), 0) : BAD_PTR; }
static uint32_t API link_at(void *f, uint32_t i, LinkKey *key) { return link_properties_at(&link_of(f)->properties, i, key); }
static uint32_t API link_get_value(void *f, const LinkKey *key, LinkVariant *value) {
    return link_properties_get(&link_of(f)->properties, key, value);
}
static uint32_t API link_set_value(void *f, const LinkKey *key, const LinkVariant *value) {
    uint32_t hr = link_properties_set(&link_of(f)->properties, key, value);
    if (!hr) link_of(f)->dirty = 1;
    return hr;
}
// The values reach the file with IPersistFile::Save.
static uint32_t API link_commit(void *f) { return (void)f, 0; }

static uint32_t API link_class_id(void *f, Guid *id) { return (void)f, id ? (*id = link_class, 0) : BAD_PTR; }
static uint32_t API link_is_dirty(void *f) { return !link_of(f)->dirty; }
static uint32_t API link_completed(void *f, const uint16_t *name) { return (void)f, (void)name, 0; }
static uint32_t link_error(void) {
    uint32_t e = GetLastError();
    return e ? 0x80070000u | (e & 0xffff) : 0x80004005u;
}
static uint32_t link_u32(const uint8_t *p) { return p[0] | p[1] << 8 | p[2] << 16 | (uint32_t)p[3] << 24; }
static uint32_t link_u16(const uint8_t *p) { return p[0] | p[1] << 8; }
static uint8_t *link_store(uint8_t *p, uint32_t value, unsigned bytes) {
    for (; bytes; --bytes, value >>= 8) *p++ = (uint8_t)value;
    return p;
}
static uint32_t link_units(const uint16_t *s) {
    uint32_t n = 0;
    while (s[n]) ++n;
    return n;
}
static void link_remember(ShellLink *l, const uint16_t *name) {
    if (link_units(name) < LINK_UNITS)
        for (uint32_t i = 0; !i || name[i - 1]; ++i) l->name[i] = name[i];
}
// Texts and target take less than half, the properties at most the other half.
enum { LINK_BYTES = 2 * LINK_PROPERTY_BYTES };
static uint32_t API link_save(void *f, const uint16_t *name, int remember) {
    static const uint32_t bits[] = {4, 0x10, 0x20, 0x40};
    ShellLink *l = link_of(f);
    if (!name) name = l->name;
    if (!*name) return INVALID_ARG;
    uint8_t *data = malloc(LINK_BYTES), *p = data;
    if (!data) return 0x8007000eu;
    uint32_t flags = 0x80, path = link_units(l->text[LINK_PATH]); // Unicode strings
    if (path) flags |= 2;
    for (int i = 0; i < 4; ++i)
        if (l->text[i][0]) flags |= bits[i];
    p = link_store(p, 0x4c, 4);
    for (unsigned i = 0; i < 16; ++i) *p++ = link_class.bytes[i];
    p = link_store(p, flags, 4);
    p = link_store(p, 0x20, 4);
    for (unsigned i = 0; i < 28; ++i) *p++ = 0; // times and size of the target are optional
    p = link_store(p, (uint32_t)l->index, 4);
    p = link_store(p, (uint32_t)l->show, 4);
    p = link_store(p, l->hotkey, 2);
    for (unsigned i = 0; i < 10; ++i) *p++ = 0;
    if (path) {
        // LinkInfo with a fixed drive, the path in both encodings, no suffix.
        enum { HEAD = 0x24, VOLUME = 17 };
        uint32_t narrow = HEAD + VOLUME, suffix = narrow + path + 1, wide = suffix + 1, end = wide + 2 * path + 2;
        const uint32_t head[] = {end + 2, HEAD, 1, HEAD, narrow, 0, suffix, wide, end, VOLUME, 3, 0, 16};
        for (unsigned i = 0; i < sizeof head / sizeof *head; ++i) p = link_store(p, head[i], 4);
        *p++ = 0;
        for (uint32_t i = 0; i <= path; ++i) *p++ = l->text[LINK_PATH][i] < 128 ? (uint8_t)l->text[LINK_PATH][i] : '?';
        *p++ = 0;
        for (uint32_t i = 0; i <= path; ++i) p = link_store(p, l->text[LINK_PATH][i], 2);
        p = link_store(p, 0, 2);
    }
    for (int i = 0; i < 4; ++i) {
        uint32_t n = link_units(l->text[i]);
        if (!n) continue;
        p = link_store(p, n, 2);
        for (uint32_t k = 0; k < n; ++k) p = link_store(p, l->text[i][k], 2);
    }
    p = link_properties_write(&l->properties, p);
    p = link_store(p, 0, 4);
    uint32_t hr = 0, written = 0, size = (uint32_t)(p - data);
    uintptr_t file = CreateFileW(name, 0x40000000u, 0, NULL, 2, 0x80, 0); // CREATE_ALWAYS
    if (file == (uintptr_t)-1) hr = link_error();
    else {
        if (!WriteFile(file, data, size, &written, NULL) || written != size) hr = link_error();
        CloseHandle(file);
    }
    free(data);
    if (!hr && remember) {
        link_remember(l, name);
        l->dirty = 0;
    }
    return hr;
}
static uint32_t link_parse(ShellLink *l, const uint8_t *data, uint32_t size) {
    static const uint32_t bits[] = {4, 8, 0x10, 0x20, 0x40};
    static const int which[] = {LINK_DESCRIPTION, -1, LINK_FOLDER, LINK_ARGUMENTS, LINK_ICON};
    const uint32_t bad = 0x80004005u;
    if (size < 0x4c || link_u32(data) != 0x4c) return bad;
    for (unsigned i = 0; i < 16; ++i)
        if (data[4 + i] != link_class.bytes[i]) return bad;
    uint32_t flags = link_u32(data + 0x14), at = 0x4c;
    for (int i = 0; i < LINK_TEXTS; ++i) l->text[i][0] = 0;
    l->index = (int)link_u32(data + 0x38), l->show = (int)link_u32(data + 0x3c), l->hotkey = link_u16(data + 0x40);
    if (flags & 1) { // LinkTargetIDList
        if (size - at < 2) return bad;
        uint32_t n = 2 + link_u16(data + at);
        if (n > size - at) return bad;
        at += n;
    }
    if (flags & 2) {
        const uint8_t *info = data + at;
        uint32_t n = size - at >= 28 ? link_u32(info) : 0;
        if (n < 28 || n > size - at) return bad;
        uint32_t head = link_u32(info + 4), wide = head >= 0x24 && n >= 0x24 ? link_u32(info + 28) : 0, i = 0;
        uint32_t start = wide ? wide : link_u32(info + 16), step = wide ? 2 : 1;
        uint16_t *out = l->text[LINK_PATH];
        if (link_u32(info + 8) & 1 && start)
            for (; i < LINK_UNITS - 1 && start < n && step <= n - start; start += step, ++i)
                if (!(out[i] = wide ? link_u16(info + start) : info[start])) break;
        out[i] = 0;
        at += n;
    }
    for (int k = 0; k < 5; ++k) {
        if (!(flags & bits[k])) continue;
        uint32_t step = flags & 0x80 ? 2 : 1, n = size - at >= 2 ? link_u16(data + at) : 65536;
        if (n * step > size - at - 2) return bad;
        at += 2;
        for (uint32_t i = 0; which[k] >= 0 && i <= n && i < LINK_UNITS; ++i)
            l->text[which[k]][i] = i == n || i == LINK_UNITS - 1 ? 0 : step == 2 ? link_u16(data + at + 2 * i) : data[at + i];
        at += n * step;
    }
    link_properties_clear(&l->properties);
    while (size - at >= 8) { // ExtraData
        uint32_t n = link_u32(data + at);
        if (n < 8 || n > size - at) break;
        if (link_u32(data + at + 4) == LINK_PROPERTY_BLOCK) link_properties_read(&l->properties, data + at + 8, n - 8);
        at += n;
    }
    return 0;
}
static uint32_t API link_load(void *f, const uint16_t *name, uint32_t mode) {
    (void)mode;
    if (!name) return INVALID_ARG;
    uintptr_t file = CreateFileW(name, 0x80000000u, 1, NULL, 3, 0x80, 0);
    if (file == (uintptr_t)-1) return link_error();
    uint8_t *data = malloc(LINK_BYTES);
    uint32_t size = 0, hr = !data ? 0x8007000eu : ReadFile(file, data, LINK_BYTES, &size, NULL) ? 0 : link_error();
    CloseHandle(file);
    if (!hr && !(hr = link_parse(link_of(f), data, size))) {
        link_remember(link_of(f), name);
        link_of(f)->dirty = 0;
    }
    if (data) free(data);
    return hr;
}
static uint32_t API link_current(void *f, uint16_t **out) {
    if (!out) return BAD_PTR;
    const uint16_t *s = link_of(f)->name;
    if (!*s) s = u"*.lnk";
    uint32_t n = link_units(s);
    if (!(*out = CoTaskMemAlloc(2 * n + 2))) return 0x8007000eu;
    for (uint32_t i = 0; i <= n; ++i) (*out)[i] = s[i];
    return !link_of(f)->name[0]; // S_FALSE for the default prompt
}
#define LINK_METHODS(a) { \
    link_query, link_add, link_release, link_get##a##_path, link_get_list, link_set_list, link_get##a##_description, \
    link_set##a##_description, link_get##a##_folder, link_set##a##_folder, link_get##a##_arguments, \
    link_set##a##_arguments, link_get_key, link_set_key, link_get_show, link_set_show, link_get##a##_icon, \
    link_set##a##_icon, link_relative, link_resolve, link_set##a##_path}
static const void *const link_wide_vt[21] = LINK_METHODS();
static const void *const link_ansi_vt[21] = LINK_METHODS(a);
#undef LINK_METHODS
static const void *const link_file_vt[9] = {
    link_query, link_add, link_release, link_class_id, link_is_dirty, link_load, link_save, link_completed, link_current,
};
static const void *const link_store_vt[8] = {
    link_query, link_add, link_release, link_count, link_at, link_get_value, link_set_value, link_commit,
};

static uint32_t API link_factory_query(void *self, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    static const Guid factory = {{1, [8] = 0xc0, [15] = 0x46}};
    if (!out) return BAD_PTR;
    *out = iid && (equal_id(iid, &unknown) || equal_id(iid, &factory)) ? self : NULL;
    return *out ? 0 : 0x80004002u;
}
static uint32_t API link_factory_ref(void *self) { return (void)self, 1; }
static uint32_t API link_create(void *self, void *outer, const Guid *iid, void **out) {
    (void)self;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (outer) return 0x80040110u; // CLASS_E_NOAGGREGATION
    ShellLink *l = malloc(sizeof *l);
    if (!l) return 0x8007000eu;
    l->wide = link_wide_vt, l->ansi = link_ansi_vt, l->file = link_file_vt, l->store = link_store_vt;
    l->properties = (LinkProperties){0};
    l->refs = 1, l->index = l->dirty = 0, l->show = 1, l->hotkey = 0, l->name[0] = 0;
    for (int i = 0; i < LINK_TEXTS; ++i) l->text[i][0] = 0;
    uint32_t hr = link_query(l, iid, out);
    link_release(l);
    return hr;
}
static uint32_t API link_lock(void *self, int lock) { return (void)self, (void)lock, 0; }
static const void *const link_factory_vt[5] = {
    link_factory_query, link_factory_ref, link_factory_ref, link_create, link_lock,
};
static const void *const *link_factory = link_factory_vt; // resident, not counted

int wxe_link_class(const void *id) { return equal_id(id, &link_class); }
uint32_t wxe_link_factory(const void *iid, void **out) { return link_factory_query(&link_factory, iid, out); }

static int link_text(uint16_t *out, uint32_t room, const void *s, int wide) {
    uint32_t n = 0;
    if (!wide) return MultiByteToWideChar(0, 0, s, -1, out, (int)room) > 0;
    for (const uint16_t *from = s; n < room; ++n)
        if (!(out[n] = from[n])) return 1;
    return 0;
}
ShortcutStart *wxe_shortcut_start(const void *name, const void *arguments, int wide) {
    void *file = NULL;
    uint32_t error = link_create(NULL, NULL, &link_file, &file) ? 8 : 0, n;
    ShortcutStart *start = error ? NULL : malloc(sizeof *start);
    if (!start) error = 8; // ERROR_NOT_ENOUGH_MEMORY
    if (!error && !link_text(start->arguments, 2048, name, wide)) error = 206; // ERROR_FILENAME_EXCED_RANGE
    if (!error) {
        uint32_t hr = link_load(file, start->arguments, 0);
        if (hr) error = hr >> 16 == 0x8007 ? hr & 0xffff : 1155; // ERROR_NO_ASSOCIATION
    }
    if (!error) {
        const ShellLink *l = link_of(file);
        start->show = l->show;
        link_text(start->program, 1024, l->text[LINK_PATH], 1);
        n = ExpandEnvironmentStringsW(l->text[LINK_FOLDER], start->folder, 1024);
        if (!n || n > 1024) start->folder[0] = 0;
        link_text(start->arguments, 2048, l->text[LINK_ARGUMENTS], 1);
        n = link_units(start->arguments);
        if (arguments) {
            if (n) start->arguments[n++] = ' ';
            if (!link_text(start->arguments + n, 2048 - n, arguments, wide)) error = 206;
        }
        if (!start->program[0]) error = 1155; // to a printer or a folder of the shell
    }
    if (file) link_release(file);
    if (!error) return start;
    if (start) free(start);
    SetLastError(error);
    return NULL;
}
