// SPDX-License-Identifier: MIT
// PE32+: paths, items and icons of the shell.
#include "calls64.h"

long RegCopyTreeW(Handle, const u16 *, Handle);
void *ILCombine(const void *, const void *);
void ILFree(void *);
u32 SHCreateItemFromIDList(const void *, const void *, void **);
int SHGetPathFromIDListW(const void *, u16 *);
u32 ExtractIconExW(const u16 *, int, Handle *, Handle *, u32);
Handle ShellExecuteW(Handle, const u16 *, const u16 *, const u16 *, const u16 *, int);
Handle CopyIcon(Handle);
Handle LoadIconW(Handle, const u16 *);
DISPATCH_IMPORT Handle GetForegroundWindow(void);
DISPATCH_IMPORT int GetSystemMetrics(int);
int GetWindowRect(Handle, Rect *);
static const u8 shell_item[16] = {0x1e, 0x6d, 0x82, 0x43, 0x18, 0xe7, 0xee, 0x42, 0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe};

EXPORT int PathIsLFNFileSpecW(const u16 *name) {
    u32 base = 0, extension = 0, dot = 0;
    for (; name && *name; ++name) {
        if (*name == ' ' || (*name == '.' && dot)) return 1;
        if (*name == '.') dot = 1;
        else if (dot ? ++extension > 3 : ++base > 8) return 1;
    }
    return 0;
}
EXPORT int PathIsUNCServerW(const u16 *path) {
    if (!path || path[0] != '\\' || path[1] != '\\') return 0;
    for (path += 2; *path; ++path)
        if (*path == '\\') return 0;
    return 1;
}
EXPORT int PathUnquoteSpacesW(u16 *path) {
    u32 n = 0;
    while (path && path[n]) ++n;
    if (n < 2 || path[0] != '"' || path[n - 1] != '"') return 0;
    for (u32 i = 1; i + 1 < n; ++i) path[i - 1] = path[i];
    path[n - 2] = 0;
    return 1;
}
EXPORT u32 SHCopyKeyW(Handle from, const u16 *name, Handle to, u32 reserved) {
    (void)reserved;
    return (u32)RegCopyTreeW(from, name, to);
}
static u32 stream_all(Object *stream, void *data, u32 n, u32 slot) {
    u32 done = 0;
    if (!stream) return 0x80070057;
    u32 hr = ((u32 (*)(void *, void *, u32, u32 *))stream->vt[slot])(stream, data, n, &done);
    return hr >> 31 ? hr : done == n ? 0 : 0x80004005;
}
EXPORT u32 IStream_Read(Object *stream, void *data, u32 n) { return stream_all(stream, data, n, 3); }
EXPORT u32 IStream_Write(Object *stream, const void *data, u32 n) { return stream_all(stream, (void *)data, n, 4); }
EXPORT u32 SHCreateShellItem(const void *parent, void *folder, const void *child, void **out) {
    void *above = NULL, *whole;
    if (!out) return 0x80004003;
    *out = NULL;
    if (!child) return 0x80070057;
    if (!parent && !folder) return SHCreateItemFromIDList(child, shell_item, out);
    if (!parent) {
        static const u8 persist_folder[16] = {0xf0, 0xd9, 0xc3, 0x1a, 0x5c, 0x17, 0xd1, 0x11, 0x95, 0xbe, 0, 0x60, 0x97, 0x97, 0xea, 0x4f};
        Object *known;
        u32 hr = ((u32 (*)(void *, const void *, Object **))((Object *)folder)->vt[0])(folder, persist_folder, &known);
        if (hr >> 31) return hr;
        hr = ((u32 (*)(void *, void **))known->vt[5])(known, &above); // GetCurFolder
        ((u32 (*)(void *))known->vt[2])(known);
        if (hr >> 31) return hr;
        parent = above;
    }
    whole = ILCombine(parent, child);
    u32 hr = whole ? SHCreateItemFromIDList(whole, shell_item, out) : 0x8007000e;
    ILFree(whole);
    ILFree(above);
    return hr;
}
EXPORT u32 SHOpenFolderAndSelectItems(const void *folder, u32 count, const void **items, u32 flags) {
    u16 path[1024];
    (void)items;
    if (!folder || flags & ~3u) return 0x80070057;
    if (!SHGetPathFromIDListW(folder, path)) return 0x80070057;
    if (!count) { // The list names the item, so open the folder around it.
        u32 n = 0, cut = 0;
        for (; path[n]; ++n)
            if (path[n] == '\\' && path[n + 1]) cut = n;
        if (cut > 2) path[cut] = 0;
    }
    return ShellExecuteW(0, L"open", path, NULL, NULL, 1) > 32 ? 0 : 0x80004005;
}
EXPORT Handle DuplicateIcon(Handle module, Handle icon) { return (void)module, CopyIcon(icon); }
EXPORT Handle ExtractAssociatedIconW(Handle module, u16 *path, u16 *index) {
    Handle icon = 0;
    (void)module;
    if (!path || !index) return (Handle)fail_with(87);
    if (ExtractIconExW(path, *index, &icon, NULL, 1) == 1 && icon) return icon;
    return CopyIcon(LoadIconW(0, (const u16 *)32512));
}
EXPORT u32 SHAssocEnumHandlersForProtocolByApplication(const u16 *protocol, const void *iid, void **out) {
    if (!out) return 0x80004003;
    *out = NULL;
    return protocol && iid ? 0x80070490 : 0x80070057; // No application is registered for the protocol.
}
// Programs ask before they show a hint. Only a foreground window that covers
// the whole screen, such as a running presentation, keeps hints away.
EXPORT u32 SHQueryUserNotificationState(int *state) {
    if (!state) return 0x80070057;
    Handle front = GetForegroundWindow();
    Rect r;
    int covers = front && GetWindowRect(front, &r) && r.left <= 0 && r.top <= 0 && r.right >= GetSystemMetrics(0) &&
                 r.bottom >= GetSystemMetrics(1);
    *state = covers ? 2 : 5; // QUNS_BUSY or QUNS_ACCEPTS_NOTIFICATIONS
    return 0;
}
