// SPDX-License-Identifier: MIT
// Opaque WXE file-system ITEMIDLIST. Each component has a byte count,
// a private tag and UTF-16 text. The final zero count ends the list.
#pragma once
enum { ITEM_TAG = 0x5857, ITEM_LIMIT = 260 };
static int item_component(const uint16_t *name, unsigned n, int drive) {
    if (drive) return n == 2 && name[1] == ':' &&
        (name[0] | 32) >= 'a' && (name[0] | 32) <= 'z';
    if (!n || (name[0] == '.' && (n == 1 || (n == 2 && name[1] == '.')))) return 0;
    for (unsigned i = 0; i < n; ++i) {
        uint16_t c = name[i];
        if (c < 32 || c == ':' || c == '?' || c == '*' || c == '"' ||
            c == '<' || c == '>' || c == '|' || c == '/' || c == '\\') return 0;
    }
    return 1;
}
static uint32_t item_attributes(uint32_t flags) {
    uint32_t available = 0x40000000u; // SFGAO_FILESYSTEM
    if (flags & 16) available |= 0x20000000u;
    if (flags & 1) available |= 0x00040000u;
    if (flags & 2) available |= 0x00080000u;
    return available;
}
// A native Save As result names a validated destination that may not
// exist yet. Public SHParseDisplayName must still require an existing item.
static uint32_t parse_item_path(const uint16_t *name, uint16_t **out, uint32_t mask,
                                uint32_t *attrs, int selected_save_path) {
    if (attrs) *attrs = 0;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!name || !*name) return INVALID_ARG;
    unsigned n = 0;
    while (n < ITEM_LIMIT && name[n]) ++n;
    if (n == ITEM_LIMIT) return 0x800700ceu;
    int native = name[0] == '/';
    if (!native && (n < 3 || (name[2] != '\\' && name[2] != '/'))) return 0x8007007bu;
    uint16_t buf[ITEM_LIMIT * 2 + 1];
    unsigned used = 0, start = 0;
    // Native file pickers return absolute guest paths. Keep '/' as its
    // own root item so these can never be reinterpreted as drive C.
    if (native) {
        buf[used++] = 6;
        buf[used++] = ITEM_TAG;
        buf[used++] = '/';
        start = 1;
    }
    for (unsigned i = start; i <= n; ++i) {
        if (native && name[i] == '\\') return 0x8007007bu;
        if (i < n && name[i] != '\\' && name[i] != '/') continue;
        if (i == n && start == n) break;
        unsigned count = i - start;
        if (!item_component(name + start, count, !used)) return 0x8007007bu;
        buf[used++] = (uint16_t)((count + 2) * 2);
        buf[used++] = ITEM_TAG;
        while (start < i) buf[used++] = name[start++];
        ++start;
    }
    buf[used++] = 0;
    uint32_t flags = selected_save_path ? 0 : GetFileAttributesW(name);
    if (flags == UINT32_MAX) return 0x80070002u;
    uint16_t *list = CoTaskMemAlloc(used * sizeof(*list));
    if (!list) return 0x8007000eu;
    for (unsigned i = 0; i < used; ++i) list[i] = buf[i];
    *out = list;
    if (attrs) *attrs = mask & item_attributes(flags);
    return 0;
}
uint32_t WIN(SHParseDisplayName, 20)
SHParseDisplayName(const uint16_t *name, void *ctx, uint16_t **out, uint32_t mask, uint32_t *attrs) {
    (void)ctx;
    return parse_item_path(name, out, mask, attrs, 0);
}
typedef uint16_t *ItemList;
// Shell item lists can contain opaque, odd-sized records. Read each
// length without assuming alignment and copy just one final terminator.
static int item_bytes(const uint8_t *list, size_t *len, const uint8_t **last) {
    *len = 0;
    while (list) {
        size_t cb = list[0] | ((size_t)list[1] << 8);
        if (!cb) break;
        if (cb < 2 || *len > UINT32_MAX - cb - 2) return 0;
        if (last) *last = list;
        *len += cb;
        list += cb;
    }
    return 1;
}
uint32_t WIN(ILGetSize, 4) ILGetSize(const void *list) {
    size_t bytes;
    return list && item_bytes(list, &bytes, NULL) ? (uint32_t)bytes + 2 : 0;
}
typedef const uint8_t *ItemCursor;
ItemCursor WIN(ILGetNext, 4) ILGetNext(const uint8_t *list) {
    if (!list) return NULL;
    size_t cb = list[0] | ((size_t)list[1] << 8);
    return cb >= 2 ? list + cb : NULL;
}
ItemList WIN(ILCombine, 8) ILCombine(const void *first, const void *second) {
    size_t a, b;
    if ((!first && !second) || !item_bytes(first, &a, NULL) || !item_bytes(second, &b, NULL) ||
        a > UINT32_MAX - 2 - b) return NULL;
    uint8_t *out = CoTaskMemAlloc(a + b + 2);
    if (!out) return NULL;
    if (a) __builtin_memcpy(out, first, a);
    if (b) __builtin_memcpy(out + a, second, b);
    out[a+b] = out[a+b+1] = 0;
    return (ItemList)out;
}
ItemList WIN(ILClone, 4) ILClone(const void *list) {
    return ILCombine(list, NULL);
}
ItemList WIN(ILFindLastID, 4) ILFindLastID(const uint8_t *list) {
    const uint8_t *last = list;
    size_t bytes;
    return item_bytes(list, &bytes, &last) ? (ItemList)last : NULL;
}
int WIN(ILRemoveLastID, 4) ILRemoveLastID(void *list) {
    uint8_t *last = (uint8_t *)ILFindLastID(list);
    if (!last || !(last[0] | last[1])) return 0;
    last[0] = last[1] = 0;
    return 1;
}
ItemList WIN(ILCloneFirst, 4) ILCloneFirst(const uint8_t *list) {
    if (!list) return NULL;
    size_t cb = list[0] | ((size_t)list[1] << 8);
    if (cb == 1) return NULL;
    uint8_t *copy = CoTaskMemAlloc(cb + 2);
    if (!copy) return NULL;
    __builtin_memcpy(copy, list, cb);
    copy[cb] = copy[cb+1] = 0;
    return (ItemList)copy;
}
ItemList WIN(ILCreateFromPathW, 4) ILCreateFromPathW(const uint16_t *name) {
    uint16_t *list;
    return SHParseDisplayName(name, NULL, &list, 0, NULL) ? NULL : list;
}
void WIN(ILFree, 4) ILFree(void *list) { CoTaskMemFree(list); }
int WIN(SHGetPathFromIDListEx, 16)
SHGetPathFromIDListEx(const uint16_t *list, uint16_t *path, uint32_t capacity, uint32_t options) {
    if (!path || !capacity) return 0;
    path[0] = 0;
    // WXE has filesystem PIDLs, but no alternate 8.3 names or printer namespace.
    if (!list || !*list || (options & ~2u)) return 0;
    uint16_t buf[ITEM_LIMIT];
    unsigned n = 0;
    int native = *list == 6 && list[1] == ITEM_TAG && list[2] == '/';
    if (native) {
        buf[n++] = '/';
        list += 3;
    }
    while (*list) {
        if ((*list & 1) || *list < 6 || *list > ITEM_LIMIT * 2 + 4 || list[1] != ITEM_TAG)
            return 0;
        unsigned count = *list / 2 - 2;
        int sep = native ? n > 1 : n != 0;
        if (n + sep + count >= ITEM_LIMIT || !item_component(list + 2, count, !n))
            return 0;
        if (sep) buf[n++] = native ? '/' : '\\';
        for (unsigned i = 0; i < count; ++i) buf[n++] = list[i+2];
        list += count + 2;
    }
    if (!native && n == 2) buf[n++] = '\\';
    if (n >= capacity) return 0;
    buf[n] = 0;
    for (unsigned i = 0; i <= n; ++i) path[i] = buf[i];
    return 1;
}

int WIN(SHGetPathFromIDListW, 8)
SHGetPathFromIDListW(const uint16_t *list, uint16_t *path) {
    return SHGetPathFromIDListEx(list, path, ITEM_LIMIT, 0);
}

#ifndef _M_IX86
__declspec(dllimport)
#endif
int API WideCharToMultiByte(uint32_t, uint32_t, const uint16_t *, int, char *, int,
                            const char *, int *);

int WIN(SHGetPathFromIDListA, 8)
SHGetPathFromIDListA(const uint16_t *list, char *path) {
    if (!path) return 0;
    uint16_t wide[ITEM_LIMIT];
    char encoded[ITEM_LIMIT];
    int bytes = SHGetPathFromIDListW(list, wide)
        ? WideCharToMultiByte(0, 0, wide, -1, encoded, ITEM_LIMIT, NULL, NULL) : 0;
    if (bytes <= 0 || bytes > ITEM_LIMIT || encoded[bytes - 1]) {
        path[0] = 0;
        return 0;
    }
    for (int i = 0; i < bytes; ++i) path[i] = encoded[i];
    return 1;
}

#ifdef _M_IX86
// There is no folder dialog for i386 programs yet. No choice is the only
// result without a folder that callers know, so leave a trace of it.
void API OutputDebugStringA(const char *);
void *WIN(SHBrowseForFolderW, 4) SHBrowseForFolderW(void *info) {
    (void)info;
    OutputDebugStringA("WXE32: SHBrowseForFolder is not supported, no folder chosen\n");
    return NULL;
}
void *WIN(SHBrowseForFolderA, 4) SHBrowseForFolderA(void *info) { return SHBrowseForFolderW(info); }
#endif

uint32_t API SHGetFolderPathW(uintptr_t, uint32_t, uintptr_t, uint32_t, uint16_t *);
#ifndef _M_IX86
uint32_t WIN(SHGetKnownFolderIDList, 16)
SHGetKnownFolderIDList(const uint8_t *id, uint32_t flags, uintptr_t token, uint16_t **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    uint16_t *path;
    uint32_t hr = SHGetKnownFolderPath(id, flags, token, &path);
    if (hr) return hr;
    hr = SHParseDisplayName(path, NULL, out, 0, NULL);
    CoTaskMemFree(path);
    return hr;
}
#endif
uint32_t WIN(SHGetFolderLocation, 20)
SHGetFolderLocation(uintptr_t hwnd, uint32_t folder, uintptr_t token, uint32_t reserved,
                    uint16_t **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (reserved) return INVALID_ARG;
    // The virtual desktop is the root of the shell namespace.
    if (!(folder & ~0xf000u)) {
        uint16_t *root = CoTaskMemAlloc(sizeof *root);
        if (!root) return 0x8007000eu;
        *root = 0;
        *out = root;
        return 0;
    }
    uint16_t path[ITEM_LIMIT];
    uint32_t hr = SHGetFolderPathW(hwnd, folder, token, 0, path);
    if (hr) return hr;
    return SHParseDisplayName(path, NULL, out, 0, NULL);
}
uint32_t WIN(SHGetSpecialFolderLocation, 12)
SHGetSpecialFolderLocation(uintptr_t hwnd, uint32_t folder, uint16_t **out) {
    return SHGetFolderLocation(hwnd, folder, 0, 0, out);
}

#ifdef _M_IX86
// SHELL32 ordinal 89 returns a caller-owned PIDL, not an HRESULT.
ItemList API SHCloneSpecialIDList(uintptr_t hwnd, uint32_t folder, int create) {
    ItemList result = NULL;
    if (SHGetSpecialFolderLocation(hwnd, folder | (create ? 0x8000 : 0), &result))
        return NULL;
    return result;
}
#endif

// An explicit AppUserModelID is process metadata, independent of both
// package identity and the path of the currently loaded executable.
static uint16_t explicit_app_id[129];
uint32_t WIN(SetCurrentProcessExplicitAppUserModelID, 4)
SetCurrentProcessExplicitAppUserModelID(const uint16_t *value) {
    if (!value) return INVALID_ARG;
    unsigned n = 0;
    while (n <= 128 && value[n]) ++n;
    if (!n || n > 128) return INVALID_ARG;
    enter();
    __builtin_memcpy(explicit_app_id, value, (n + 1) * 2);
    leave();
    return 0;
}
uint32_t WIN(GetCurrentProcessExplicitAppUserModelID, 4)
GetCurrentProcessExplicitAppUserModelID(uint16_t **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    uint16_t copy[129];
    enter();
    __builtin_memcpy(copy, explicit_app_id, sizeof copy);
    leave();
    if (!copy[0]) return 0x80004005u;
    unsigned n = 0;
    while (copy[n]) ++n;
    *out = CoTaskMemAlloc((n + 1) * 2);
    if (!*out) return 0x8007000eu;
    __builtin_memcpy(*out, copy, (n + 1) * 2);
    return 0;
}

// The desktop is the root of the shell namespace. Filesystem PIDLs
// relative to it are absolute, so share the existing path codec.
typedef struct {
    const void *const *vt;
    uint32_t refs;
    ItemList base; // Absolute folder, NULL for the virtual desktop.
} DesktopFolder;
static uint32_t API desktop_add(DesktopFolder *self) {
    return __atomic_add_fetch(&self->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API desktop_release(DesktopFolder *self) {
    uint32_t refs = __atomic_sub_fetch(&self->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        ILFree(self->base);
        CoTaskMemFree(self);
    }
    return refs;
}
static uint32_t API desktop_query(DesktopFolder *self, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    static const Guid shell_folder = {{0xe6,0x14,0x02,0,[8] = 0xc0,[15] = 0x46}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    if (!equal_id(iid, &shell_folder) && !equal_id(iid, &unknown)) return 0x80004002u;
    desktop_add(self);
    *out = self;
    return 0;
}
static uint32_t API desktop_parse(DesktopFolder *self, uintptr_t owner, void *ctx,
        const uint16_t *name, uint32_t *eaten, ItemList *out, uint32_t *attrs) {
    (void)owner;
    if (eaten) *eaten = 0;
    uint32_t mask = attrs ? *attrs : 0;
    if (attrs) *attrs = 0;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!name || !*name) return INVALID_ARG;
    uint16_t full[ITEM_LIMIT];
    size_t prefix = 0;
    if (self->base) {
        if (!SHGetPathFromIDListW(self->base, full) || !item_bytes((uint8_t *)self->base, &prefix, NULL))
            return INVALID_ARG;
        unsigned n = 0;
        while (full[n]) ++n;
        uint16_t sep = full[0] == '/' ? '/' : '\\';
        if (full[n-1] != sep) full[n++] = sep;
        for (unsigned i = 0; ; ++i) {
            if (n >= ITEM_LIMIT) return 0x800700ceu;
            if (!(full[n++] = name[i])) break;
        }
    }
    uint32_t hr = SHParseDisplayName(self->base ? full : name, ctx, out, mask, attrs);
    if (hr) return hr;
    if (prefix) {
        ItemList relative = ILClone((uint8_t *)*out + prefix);
        ILFree(*out);
        *out = relative;
        if (!relative) return 0x8007000eu;
    }
    if (eaten) while (name[*eaten]) ++*eaten;
    return 0;
}
static int desktop_path(DesktopFolder *self, const uint16_t *list, uint16_t *path) {
    if (!list) return 0;
    if (!self->base) return SHGetPathFromIDListW(list, path);
    ItemList full = ILCombine(self->base, list);
    int ok = SHGetPathFromIDListW(full, path);
    ILFree(full);
    return ok;
}
static uint32_t API desktop_attributes(DesktopFolder *self, uint32_t count,
        const ItemList *lists, uint32_t *attrs) {
    if (!attrs) return BAD_PTR;
    uint32_t mask = *attrs;
    *attrs = 0;
    if (count && !lists) return INVALID_ARG;
    if (!count) {
        if (self->base) {
            uint16_t path[ITEM_LIMIT];
            if (!SHGetPathFromIDListW(self->base, path)) return INVALID_ARG;
            uint32_t flags = GetFileAttributesW(path);
            if (flags == UINT32_MAX) return 0x80070002u;
            mask &= item_attributes(flags);
        } else mask &= 0x20000000u;
    }
    for (uint32_t i = 0; i < count; ++i) {
        uint16_t path[ITEM_LIMIT];
        if (!desktop_path(self, lists[i], path)) return INVALID_ARG;
        uint32_t flags = GetFileAttributesW(path);
        if (flags == UINT32_MAX) return 0x80070002u;
        mask &= item_attributes(flags);
    }
    *attrs = mask;
    return 0;
}
typedef struct { uint32_t type; uint16_t *text; } ShellString;
static uint32_t API desktop_display(DesktopFolder *self, const uint16_t *list,
        uint32_t flags, ShellString *out) {
    if (!out) return BAD_PTR;
    out->type = 0; // STRRET_WSTR
    out->text = NULL;
    uint16_t path[ITEM_LIMIT];
    if (!desktop_path(self, list, path)) return INVALID_ARG;
    unsigned start = 0, end = 0;
    while (path[end]) {
        if ((path[end] == '\\' || path[end] == '/') && path[end+1] && ((flags & 1) || !(flags & 0x8000)))
            start = end + 1;
        ++end;
    }
    unsigned bytes = (end - start + 1) * sizeof(uint16_t);
    out->text = CoTaskMemAlloc(bytes);
    if (!out->text) return 0x8007000eu;
    __builtin_memcpy(out->text, path + start, bytes);
    return 0;
}
static uint32_t API desktop_enum(DesktopFolder *self, uintptr_t owner, uint32_t flags, void **out) {
    (void)self; (void)owner; (void)flags;
    if (out) *out = NULL;
    return NOT_IMPL;
}
static uint32_t API desktop_bind(DesktopFolder *self, ItemList list, void *ctx,
        const Guid *iid, void **out) {
    (void)ctx;
    if (!out) return BAD_PTR;
    *out = NULL;
    uint16_t path[ITEM_LIMIT];
    if (!desktop_path(self, list, path)) return INVALID_ARG;
    uint32_t flags = GetFileAttributesW(path);
    if (flags == UINT32_MAX) return 0x80070002u;
    if (!(flags & 16)) return 0x8007010bu;
    DesktopFolder *folder = CoTaskMemAlloc(sizeof *folder);
    if (!folder) return 0x8007000eu;
    folder->vt = self->vt;
    folder->refs = 1;
    folder->base = ILCombine(self->base, list);
    uint32_t hr = folder->base ? desktop_query(folder, iid, out) : 0x8007000eu;
    desktop_release(folder);
    return hr;
}
static uint32_t API desktop_storage(DesktopFolder *self, ItemList list, void *ctx,
        const Guid *iid, void **out) {
    (void)self; (void)list; (void)ctx; (void)iid;
    if (out) *out = NULL;
    return NOT_IMPL;
}
static int compare_paths(const uint16_t *first, const uint16_t *second) {
    for (unsigned i = 0; ; ++i) {
        uint16_t x = first[i], y = second[i];
        if (x >= 'A' && x <= 'Z') x += 32;
        if (y >= 'A' && y <= 'Z') y += 32;
        if (x != y) return x < y ? -1 : 1;
        if (!x) return 0;
    }
}
static uint32_t API desktop_compare(DesktopFolder *self, uintptr_t sort, ItemList a, ItemList b) {
    if (sort & 0xffff) return INVALID_ARG;
    uint16_t first[ITEM_LIMIT], second[ITEM_LIMIT];
    if (!desktop_path(self, a, first) || !desktop_path(self, b, second)) return INVALID_ARG;
    return (uint16_t)compare_paths(first, second);
}
static uint32_t API desktop_view(DesktopFolder *self, uintptr_t owner, const Guid *iid, void **out) {
    (void)self; (void)owner; (void)iid;
    if (out) *out = NULL;
    return NOT_IMPL;
}
static uint32_t API desktop_ui(DesktopFolder *self, uintptr_t owner, uint32_t count,
        const ItemList *items, const Guid *iid, uint32_t *reserved, void **out) {
    (void)count; (void)items; (void)reserved;
    return desktop_view(self, owner, iid, out);
}
static uint32_t API desktop_rename(DesktopFolder *self, uintptr_t owner, ItemList item,
        const uint16_t *name, uint32_t flags, ItemList *out) {
    (void)self; (void)owner; (void)item; (void)name; (void)flags;
    if (out) *out = NULL;
    return NOT_IMPL;
}
uint32_t WIN(SHGetDesktopFolder, 4) SHGetDesktopFolder(DesktopFolder **out) {
    static const void *const vt[] = {
        desktop_query, desktop_add, desktop_release, desktop_parse, desktop_enum,
        desktop_bind, desktop_storage, desktop_compare, desktop_view, desktop_attributes,
        desktop_ui, desktop_display, desktop_rename
    };
    if (!out) return BAD_PTR;
    *out = CoTaskMemAlloc(sizeof **out);
    if (!*out) return 0x8007000eu;
    (*out)->base = NULL;
    (*out)->vt = vt;
    (*out)->refs = 1;
    return 0;
}

uint32_t WIN(SHBindToParent, 16)
SHBindToParent(const uint16_t *list, const Guid *iid, void **out, const uint16_t **child) {
    if (child) *child = NULL;
    if (!out) return BAD_PTR;
    *out = NULL;
    const uint16_t *last = ILFindLastID((const uint8_t *)list);
    if (!last || !(((const uint8_t *)last)[0] | ((const uint8_t *)last)[1])) return INVALID_ARG;
    DesktopFolder *desktop;
    uint32_t hr = SHGetDesktopFolder(&desktop);
    if (hr) return hr;
    if (last == list) {
        hr = desktop_query(desktop, iid, out);
    } else {
        ItemList parent = ILClone(list);
        if (!parent) hr = 0x8007000eu;
        else {
            ILRemoveLastID(parent);
            hr = desktop_bind(desktop, parent, NULL, iid, out);
            ILFree(parent);
        }
    }
    desktop_release(desktop);
    if (!hr && child) *child = last; // borrowed from the input list
    return hr;
}

// A filesystem IShellItem owns the same absolute PIDL as a bound folder.
// Its interface and reference count are independent of its source folder.
typedef DesktopFolder ShellItem;
static const Guid shell_item_id = {{0x1e,0x6d,0x82,0x43,0x18,0xe7,0xee,0x42,
                                    0xbc,0x55,0xa1,0xe2,0x61,0xc3,0x7b,0xfe}};
static uint32_t API item_query(ShellItem *self, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    if (!equal_id(iid, &shell_item_id) && !equal_id(iid, &unknown)) return 0x80004002u;
    desktop_add(self);
    *out = self;
    return 0;
}
#ifdef _M_X64
typedef struct Stream Stream;
uint32_t SHCreateStreamOnFileEx(const uint16_t *, uint32_t, uint32_t, int, Stream *, Stream **);
static uint32_t item_stream(ShellItem *self, void *ctx, const Guid *iid, void **out) {
    static const Guid stream_iid = {{0x0c, [8] = 0xc0, [15] = 0x46}};
    if (!equal_id(iid, &stream_iid)) return 0x80004002u;
    // A binding context can request different storage modes. Only the
    // default read-only stream is supported.
    if (ctx) return NOT_IMPL;
    uint16_t path[ITEM_LIMIT];
    if (!SHGetPathFromIDListW(self->base, path)) return INVALID_ARG;
    uint32_t attrs = GetFileAttributesW(path);
    if (attrs == UINT32_MAX) return 0x80070002u;
    if (attrs & 16) return 0x80070005u;
    Stream *stream;
    uint32_t hr = SHCreateStreamOnFileEx(path, 0x40, 0, 0, NULL, &stream);
    if (!hr) *out = stream;
    return hr;
}
#endif
static uint32_t API item_bind(ShellItem *self, void *ctx, const Guid *handler,
                              const Guid *iid, void **out) {
    // BHID_SFObject asks for the IShellFolder represented by this item.
    static const Guid folder = {{0x24,0xe2,0x81,0x39,0x59,0xf5,0xd3,0x11,
                                 0x8e,0x3a,0x00,0xc0,0x4f,0x68,0x37,0xd5}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!handler || !iid) return INVALID_ARG;
#ifdef _M_X64
    static const Guid stream = {{0xab,0xb3,0xeb,0x1c,0x10,0x7c,0x9a,0x49,
                                 0xa4,0x17,0x92,0xca,0x16,0xc4,0xcb,0x83}};
    if (equal_id(handler, &stream)) return item_stream(self, ctx, iid, out);
#endif
    if (!equal_id(handler, &folder)) return 0x800401e6u;
    DesktopFolder *root;
    uint32_t hr = SHGetDesktopFolder(&root);
    if (hr) return hr;
    hr = desktop_bind(root, self->base, ctx, iid, out);
    desktop_release(root);
    return hr;
}
static uint32_t item_take(ItemList, const Guid *, void **);
static uint32_t API item_parent(ShellItem *self, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    ItemList parent = ILClone(self->base);
    if (!parent) return 0x8007000eu;
    if (!ILRemoveLastID(parent) || !*parent) {
        ILFree(parent);
        return 0x80004005u; // No virtual drive parent.
    }
    return item_take(parent, &shell_item_id, out);
}
static uint32_t API item_name(ShellItem *self, uint32_t kind, uint16_t **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    uint32_t flags;
    switch (kind) {
        case 0: case 0x80018001: case 0x80031001: case 0x8007c001:
        case 0x80080001: case 0x80094001: flags = 1; break;
        case 0x80028000: case 0x8004c000: case 0x80058000: flags = 0x8000; break;
        default: return NOT_IMPL;
    }
    DesktopFolder root = {0};
    ShellString name;
    uint32_t hr = desktop_display(&root, self->base, flags, &name);
    if (!hr) *out = name.text;
    return hr;
}
static uint32_t API item_flags(ShellItem *self, uint32_t mask, uint32_t *out) {
    if (!out) return BAD_PTR;
    *out = mask;
    uint32_t hr = desktop_attributes(self, 0, NULL, out);
    return hr ? hr : *out != mask;
}
static uint32_t API item_compare(ShellItem *self, ShellItem *other, uint32_t hints, int *order) {
    if (!order) return BAD_PTR;
    *order = 0;
    if (!other) return INVALID_ARG;
    if (hints & ~0x30000000u) return NOT_IMPL;
    uint16_t first[ITEM_LIMIT], *second = NULL;
    if (!SHGetPathFromIDListW(self->base, first)) return INVALID_ARG;
    typedef uint32_t (API *Name)(ShellItem *, uint32_t, uint16_t **);
    uint32_t hr = ((Name)other->vt[5])(other, 0x80058000, &second);
    if (hr) return hr;
    if (!second) return 0x80004005u;
    *order = compare_paths(first, second);
    CoTaskMemFree(second);
    return *order != 0;
}
static uint32_t item_take(ItemList list, const Guid *iid, void **out) {
    static const void *const vt[] = {
        item_query, desktop_add, desktop_release, item_bind, item_parent,
        item_name, item_flags, item_compare
    };
    ShellItem *item = CoTaskMemAlloc(sizeof *item);
    if (!item) {
        ILFree(list);
        return 0x8007000eu;
    }
    *item = (ShellItem){vt, 1, list};
    uint32_t hr = item_query(item, iid, out);
    desktop_release(item);
    return hr;
}
uint32_t WIN(SHCreateItemFromIDList, 12)
SHCreateItemFromIDList(const uint16_t *list, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    uint16_t path[ITEM_LIMIT];
    if (!SHGetPathFromIDListW(list, path)) return INVALID_ARG;
    ItemList copy = ILClone(list);
    return copy ? item_take(copy, iid, out) : 0x8007000eu;
}
uint32_t WIN(SHCreateItemFromParsingName, 16)
SHCreateItemFromParsingName(const uint16_t *path, void *ctx, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    ItemList list;
    uint32_t hr = SHParseDisplayName(path, ctx, &list, 0, NULL);
    return hr ? hr : item_take(list, iid, out);
}

#ifndef _M_IX86
__declspec(dllimport) void SetLastError(uint32_t);
#endif
typedef struct {
    uintptr_t icon;
    uint32_t index, attributes;
    uint16_t name[260], type[80];
} ShellFileInfo;
_Static_assert(sizeof(ShellFileInfo) == 688 + sizeof(uintptr_t), "SHFILEINFOW size");

static void shell_label(uint16_t *out, const uint16_t *s, unsigned cap) {
    unsigned i = 0;
    while (*s && i + 1 < cap)
        out[i++] = *s++;
    out[i] = 0;
}

uintptr_t WIN(SHGetFileInfoW, 20)
SHGetFileInfoW(const uint16_t *path, uint32_t attrs, ShellFileInfo *info, uint32_t size, uint32_t flags) {
    enum { PIDL = 8, USE_ATTRIBUTES = 16, DISPLAY = 0x200, TYPE = 0x400, ATTRIBUTES = 0x800 };
    if (!info || size < sizeof *info || !path || !*path ||
        ((flags & PIDL) && (flags & USE_ATTRIBUTES))) {
        SetLastError(87);
        return 0;
    }
    // No synthetic icon handles or process-wide image list indices.
    if (flags & ~(PIDL | USE_ATTRIBUTES | DISPLAY | TYPE | ATTRIBUTES)) {
        SetLastError(50);
        return 0;
    }
    uint16_t resolved[ITEM_LIMIT];
    if (flags & PIDL) {
        if (!SHGetPathFromIDListW(path, resolved)) {
            SetLastError(87);
            return 0;
        }
        path = resolved;
    }
    if (!(flags & USE_ATTRIBUTES)) {
        attrs = GetFileAttributesW(path);
        if (attrs == UINT32_MAX)
            return 0;
    }
    if (flags & DISPLAY) {
        const uint16_t *name = path;
        for (const uint16_t *p = path; *p; ++p)
            if ((*p == '\\' || *p == '/') && p[1])
                name = p + 1;
        shell_label(info->name, name, 260);
    }
    if (flags & TYPE)
        shell_label(info->type, attrs & 16 ? L"File folder" : L"File", 80);
    if (flags & ATTRIBUTES) {
        // SFGAO_FILESYSTEM, FOLDER, READONLY and HIDDEN.
        info->attributes = 0x40000000 | ((attrs & 16) ? 0x20000000 : 0)
            | ((attrs & 1) ? 0x40000 : 0) | ((attrs & 2) ? 0x80000 : 0);
    }
    return 1;
}

#ifdef _WIN64
// The anyUI file chooser lists every directory entry except "." and ".."
// with its full name. SSF masks and SHELLFLAGSTATE bit offsets differ.
void WIN(SHGetSettings, 8) SHGetSettings(uint32_t *state, uint32_t mask) {
    if (!state) return;
    static const uint32_t selectors[] = {
        0x1, 0x2, 0x8000, 0x20, 0x8, 0x80, 0x200, 0x400,
        0x800, 0x100, 0x1000, 0x2000, 0x4000, 0x800000, 0x1000000
    };
    uint32_t change = 0;
    for (unsigned i = 0; i < sizeof selectors / sizeof selectors[0]; ++i)
        if (selectors[i] & mask) change |= 1u << i;
    // Show all objects, extensions and system files, use double click
    // and preserve the original spelling of file names.
    const uint32_t flags = 1 | 2 | 8 | 32 | 256;
    *state = (*state & ~change) | (flags & change);
}
#endif
