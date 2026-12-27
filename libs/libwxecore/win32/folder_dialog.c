// SPDX-License-Identifier: MIT
// SHBrowseForFolder: the anyUI dialog for a folder. A callback gets a window
// before the dialog opens, which takes the folder to begin with. The texts and
// states that it can set for the Windows dialog have no place in this one.
#include "dispatcher.h"
#include <stddef.h>
void *malloc(size_t);
void free(void *);
DISPATCH_IMPORT u16 __stdcall RegisterClassW(const void *);
DISPATCH_IMPORT uintptr_t __stdcall CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, uintptr_t, uintptr_t, uintptr_t, void *);
DISPATCH_IMPORT int __stdcall DestroyWindow(uintptr_t);
DISPATCH_IMPORT uintptr_t __stdcall DefWindowProcW(uintptr_t, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT uintptr_t __stdcall GetAncestor(uintptr_t, u32);
DISPATCH_IMPORT u32 __stdcall GetWindowThreadProcessId(uintptr_t, u32 *);
DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#ifdef _M_IX86
uintptr_t __stdcall GetModuleHandleW(const u16 *);
int __stdcall SHGetPathFromIDListW(const void *, u16 *);
void *__stdcall ILCreateFromPathW(const u16 *);
u32 __stdcall GetWindowLongW(u32, int);
u32 __stdcall SetWindowLongW(u32, int, u32);
#define GetWindowLongPtrW GetWindowLongW
#define SetWindowLongPtrW SetWindowLongW
#else
DISPATCH_IMPORT uintptr_t GetModuleHandleW(const u16 *);
int SHGetPathFromIDListW(const void *, u16 *);
void *ILCreateFromPathW(const u16 *);
DISPATCH_IMPORT int GetOpenFileNameW(void *);
DISPATCH_IMPORT uintptr_t GetWindowLongPtrW(uintptr_t, int);
DISPATCH_IMPORT uintptr_t SetWindowLongPtrW(uintptr_t, int, uintptr_t);
#endif

enum { PATH_LIMIT = 260, TITLE_LIMIT = 256, FOLDER_REQUEST = 0x46575845 };
enum { BFFM_INITIALIZED = 1, BFFM_SETSELECTIONA = 0x466, BFFM_SETSELECTIONW = 0x467 };
typedef int (__stdcall *FolderCallback)(uintptr_t, u32, uintptr_t, uintptr_t);
typedef struct {
    uintptr_t owner;
    const void *root;
    void *name;
    const void *title;
    u32 flags;
    FolderCallback callback;
    uintptr_t data;
    int image;
} BrowseInfo; // BROWSEINFO
// The 64-bit OPENFILENAMEW, which the desktop reads for both widths.
typedef struct {
    uint64_t size, owner, instance, filters, custom, custom_index, file, capacity, title_buffer, title_capacity,
        folder, title, flags, extension, data, hook, template_name, reserved, flags_ex;
} Request;
_Static_assert(sizeof(Request) == 152 && offsetof(Request, folder) == 80 && offsetof(Request, flags) == 96, "OPENFILENAMEW");

static void copy(u16 *to, const void *from, int limit, int ansi) {
    to[0] = 0;
    if (!from) return;
    if (ansi) {
        if (!MultiByteToWideChar(0, 0, from, -1, to, limit)) to[limit - 1] = 0;
        return;
    }
    const u16 *text = from;
    int n = 0;
    for (; n < limit - 1 && text[n]; ++n) to[n] = text[n];
    to[n] = 0;
}
static uintptr_t __stdcall listener(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    u16 *folder = (u16 *)GetWindowLongPtrW(h, 0);
    if (folder && l && (m == BFFM_SETSELECTIONA || m == BFFM_SETSELECTIONW)) {
        if (w) copy(folder, (const void *)l, PATH_LIMIT, m == BFFM_SETSELECTIONA);
        else SHGetPathFromIDListW((const void *)l, folder);
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
// Lets the program name the folder to begin with.
static void ask_callback(const BrowseInfo *info, u16 *folder) {
    static const u16 name[] = L"WxeFolderDialog";
    const struct {
        u32 style; uintptr_t (__stdcall *proc)(uintptr_t, u32, uintptr_t, uintptr_t); int extra, more;
        uintptr_t module, icon, cursor, brush; const u16 *menu, *name;
    } kind = {0, listener, 0, sizeof(uintptr_t), GetModuleHandleW(NULL), 0, 0, 0, NULL, name};
    RegisterClassW(&kind); // it may be there already
    const uintptr_t h = CreateWindowExW(0, name, NULL, 0, 0, 0, 0, 0, (uintptr_t)-3, 0, kind.module, NULL);
    if (!h) return;
    SetWindowLongPtrW(h, 0, (uintptr_t)folder);
    info->callback(h, BFFM_INITIALIZED, 0, info->data);
    DestroyWindow(h);
}
static int show(Request *request) {
#ifdef _M_IX86
    return wxe_call(0x136, U(request), 0, 0, 0);
#else
    return GetOpenFileNameW(request);
#endif
}
// PATH is the folder to begin with, then the choice. Also for IFileOpenDialog.
int wxe_choose_folder(uintptr_t owner, const u16 *title, u16 *path) {
    u16 *file = malloc(PATH_LIMIT * sizeof *file);
    if (!file) return 0;
    file[0] = 0;
    // Only a top-level window of this thread can wait for the dialog.
    owner = owner ? GetAncestor(owner, 2) : 0;
    if (owner && GetWindowThreadProcessId(owner, NULL) != GetCurrentThreadId()) owner = 0;
    Request request;
    for (unsigned i = 0; i < sizeof request / 8; ++i) ((volatile uint64_t *)&request)[i] = 0;
    request.size = FOLDER_REQUEST, request.owner = owner, request.file = (uintptr_t)file, request.capacity = PATH_LIMIT;
    request.folder = (uintptr_t)path, request.title = (uintptr_t)title;
    const int chosen = show(&request) && file[0];
    if (chosen) copy(path, file, PATH_LIMIT, 0);
    free(file);
    return chosen;
}
typedef void *List;
static List browse(const BrowseInfo *info, int ansi) {
    if (!info) return NULL;
    struct { u16 path[PATH_LIMIT], title[TITLE_LIMIT]; } *t = malloc(sizeof *t);
    if (!t) return NULL;
    void *list = NULL;
    t->path[0] = 0;
    if (info->root) SHGetPathFromIDListW(info->root, t->path);
    copy(t->title, info->title, TITLE_LIMIT, ansi);
    if (info->callback) ask_callback(info, t->path);
    if (wxe_choose_folder(info->owner, t->title, t->path) && (list = ILCreateFromPathW(t->path)) && info->name) {
        // The name alone. A drive has only its path.
        const u16 *name = t->path;
        for (const u16 *p = t->path; *p; ++p)
            if ((*p == '\\' || *p == '/') && p[1]) name = p + 1;
        if (!ansi) copy(info->name, name, PATH_LIMIT, 0);
        else if (!WideCharToMultiByte(0, 0, name, -1, info->name, PATH_LIMIT, NULL, NULL)) *(char *)info->name = 0;
    }
    free(t);
    return list;
}
List WIN(SHBrowseForFolderW, 4) SHBrowseForFolderW(const BrowseInfo *info) { return browse(info, 0); }
List WIN(SHBrowseForFolderA, 4) SHBrowseForFolderA(const BrowseInfo *info) { return browse(info, 1); }
