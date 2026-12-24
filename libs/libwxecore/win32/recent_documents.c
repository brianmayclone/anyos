// SPDX-License-Identifier: MIT
// SHAddToRecentDocs: the documents a user worked with, as shortcuts in the
// Recent folder of the profile. Programs call it after every open and save.
#include "dispatcher.h"
#include "shell_link.h"
#define API __stdcall
DISPATCH_IMPORT uintptr_t API FindFirstFileW(const u16 *, void *);
DISPATCH_IMPORT int API FindNextFileW(uintptr_t, void *);
DISPATCH_IMPORT int API FindClose(uintptr_t);
DISPATCH_IMPORT int API DeleteFileW(const u16 *);
DISPATCH_IMPORT u32 API GetFileAttributesW(const u16 *);
DISPATCH_IMPORT u32 API GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
DISPATCH_IMPORT int API MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
void API CoTaskMemFree(void *);
u32 API SHGetFolderPathW(uintptr_t, u32, uintptr_t, u32, u16 *);
int API SHGetPathFromIDListW(const void *, u16 *);

enum {
    PATH = 260, RECENT_CREATE = 8 | 0x8000, // CSIDL_RECENT, CSIDL_FLAG_CREATE
    FROM_LIST = 1, FROM_PATH_A, FROM_PATH_W, APP_ITEM, APP_LIST, FROM_LINK, APP_LINK, FROM_ITEM
};
typedef struct { const void *what; const u16 *application; } AppInfo;
typedef struct { u32 attributes, times[6], size[2], reserved[2]; u16 name[PATH], alternate[14]; } Found;

static const void *const *table(const void *object) { return *(const void *const *const *)object; }

// Appends text to a path of at most PATH units. 0 when it does not fit.
static int append(u16 *path, const u16 *text) {
    unsigned n = 0;
    while (path[n]) ++n;
    for (;; ++n, ++text) {
        if (n == PATH) return path[PATH - 1] = 0;
        if (!(path[n] = *text)) return 1;
    }
}
static int item_path(const void *item, u16 *path) {
    u16 *text = NULL;
    typedef u32 (API *Name)(const void *, u32, u16 **);
    if (((Name)table(item)[5])(item, 0x80058000u, &text) || !text) return 0; // SIGDN_FILESYSPATH
    path[0] = 0;
    int ok = append(path, text);
    CoTaskMemFree(text);
    return ok;
}
static int link_path(const void *link, u16 *path) {
    typedef u32 (API *Get)(const void *, u16 *, int, void *, u32);
    return !((Get)table(link)[3])(link, path, PATH, NULL, 0) && path[0];
}
static int document_path(u32 kind, const void *from, u16 *path) {
    const AppInfo *info = from;
    path[0] = 0;
    switch (kind) {
    case FROM_LIST: return SHGetPathFromIDListW(from, path);
    case FROM_PATH_A: return MultiByteToWideChar(0, 0, from, -1, path, PATH) > 0;
    case FROM_PATH_W: return append(path, from);
    case APP_ITEM: return info->what && item_path(info->what, path);
    case APP_LIST: return info->what && SHGetPathFromIDListW(info->what, path);
    case FROM_LINK: return link_path(from, path);
    case APP_LINK: return info->what && link_path(info->what, path);
    case FROM_ITEM: return item_path(from, path);
    default: return 0;
    }
}
static void forget_all(u16 *folder) {
    Found found;
    u16 path[PATH];
    path[0] = 0;
    if (!append(path, folder) || !append(path, u"\\*.lnk")) return;
    uintptr_t search = FindFirstFileW(path, &found);
    if (search == (uintptr_t)-1) return;
    do {
        path[0] = 0;
        if (append(path, folder) && append(path, u"\\") && append(path, found.name)) DeleteFileW(path);
    } while (FindNextFileW(search, &found));
    FindClose(search);
}
static void write_link(const u16 *file, const u16 *document) {
    static const LinkClassId factory_id = {{1, [8] = 0xc0, [15] = 0x46}};
    static const LinkClassId wide_id = {{0xf9, 0x14, 2, [8] = 0xc0, [15] = 0x46}};
    static const LinkClassId persist_id = {{0x0b, 1, [8] = 0xc0, [15] = 0x46}};
    typedef u32 (API *Create)(void *, void *, const void *, void **);
    typedef u32 (API *Query)(void *, const void *, void **);
    typedef u32 (API *Release)(void *);
    typedef u32 (API *SetPath)(void *, const u16 *);
    typedef u32 (API *Save)(void *, const u16 *, int);
    void *factory, *link, *disk;
    if (wxe_link_factory(&factory_id, &factory) || ((Create)table(factory)[3])(factory, NULL, &wide_id, &link)) return;
    if (!((SetPath)table(link)[20])(link, document) && !((Query)table(link)[0])(link, &persist_id, &disk)) {
        ((Save)table(disk)[6])(disk, file, 0);
        ((Release)table(disk)[2])(disk);
    }
    ((Release)table(link)[2])(link);
}

// The list is a convenience, the function reports nothing.
void WIN(SHAddToRecentDocs, 8) SHAddToRecentDocs(u32 kind, const void *document) {
    u16 folder[PATH], given[PATH], path[PATH], *name = NULL;
    if (SHGetFolderPathW(0, RECENT_CREATE, 0, 0, folder)) return;
    if (!document) {
        forget_all(folder);
        return;
    }
    if (!document_path(kind, document, given)) return;
    u32 n = GetFullPathNameW(given, PATH, path, &name);
    if (!n || n >= PATH || !name || !*name || GetFileAttributesW(path) == 0xffffffffu) return;
    if (append(folder, u"\\") && append(folder, name) && append(folder, u".lnk")) write_link(folder, path);
}
