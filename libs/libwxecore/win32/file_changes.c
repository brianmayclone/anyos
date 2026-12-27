// SPDX-License-Identifier: MIT
// FindFirstChangeNotification for PE32 and PE32+. The handle is an event. A
// thread looks at the watched folders once in a while and sets the event when
// the names, sizes, times or attributes a program asked for are different.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
typedef struct {
    u32 attributes, created[2], accessed[2], written[2], size_high, size_low, reserved[2];
    u16 name[260], alternate[14];
} Found;
_Static_assert(sizeof(Found) == 592, "WIN32_FIND_DATAW");
DISPATCH_IMPORT uintptr_t __stdcall FindFirstFileW(const u16 *, void *);
DISPATCH_IMPORT int __stdcall FindNextFileW(uintptr_t, void *);
DISPATCH_IMPORT int __stdcall FindClose(uintptr_t);
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
DISPATCH_IMPORT uintptr_t __stdcall CreateEventW(const void *, int, int, const u16 *);
DISPATCH_IMPORT int __stdcall SetEvent(uintptr_t);
DISPATCH_IMPORT int __stdcall ResetEvent(uintptr_t);
DISPATCH_IMPORT uintptr_t __stdcall CreateThread(const void *, uintptr_t, u32 (__stdcall *)(void *), void *, u32, u32 *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
u32 API GetFullPathNameW(const u16 *, u32, u16 *, u16 **);

enum { FILE_NAME = 1, FOLDER_NAME = 2, ATTRIBUTES = 4, SIZE = 8, WRITTEN = 16, KNOWN = 0x11f };
enum { WATCHES = 64, ROOM = 520, DEEPEST = 16, MOST = 4096, PAUSE = 1000 };
typedef struct {
    uintptr_t event;
    u32 filter, seen, serial;
    int recursive, reported, again; // changed before and after the program looked
    u16 path[ROOM];
} Watch;
static Watch watches[WATCHES];
static u32 guard, worker, serials;
static void lock(void) {
    while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE)) Sleep(1);
}
static void unlock(void) { __atomic_store_n(&guard, 0, __ATOMIC_RELEASE); }
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

static u32 mix(u32 hash, u32 value) { return (hash ^ value) * 16777619u; }
// Folders list their entries in any order, so the parts are added up.
static u32 look(u16 *path, u32 end, u32 filter, int recursive, u32 depth, u32 *left) {
    static const u16 all[] = L"\\*";
    if (end + 3 > ROOM) return 0;
    for (u32 i = 0; i < 3; ++i) path[end + i] = all[i];
    Found f;
    uintptr_t find = FindFirstFileW(path, &f);
    if (find == UINTPTR_MAX) return 0;
    u32 sum = 0;
    do {
        if (f.name[0] == '.' && (!f.name[1] || (f.name[1] == '.' && !f.name[2]))) continue;
        if (!*left) break;
        --*left;
        const int folder = f.attributes & 16;
        u32 hash = 2166136261u, n = end + 1;
        for (u32 i = 0; i < end; ++i) hash = mix(hash, path[i]);
        for (u32 i = 0; i < 260 && f.name[i]; ++i) {
            if (n < ROOM) path[n++] = f.name[i];
            hash = mix(hash, f.name[i]);
        }
        const int named = filter & (folder ? FOLDER_NAME : FILE_NAME);
        if (named || filter & (ATTRIBUTES | SIZE | WRITTEN)) {
            if (filter & ATTRIBUTES) hash = mix(hash, f.attributes);
            if (filter & SIZE && !folder) hash = mix(mix(hash, f.size_low), f.size_high);
            if (filter & WRITTEN) hash = mix(mix(hash, f.written[0]), f.written[1]);
            sum += hash;
        }
        // 0x400: not into links, which may lead back
        if (recursive && folder && !(f.attributes & 0x400) && depth < DEEPEST && n < ROOM)
            sum += look(path, n, filter, 1, depth + 1, left);
    } while (FindNextFileW(find, &f));
    FindClose(find);
    return sum;
}
static u32 state_of(const Watch *w, u16 *path) {
    u32 n = 0, left = MOST;
    for (; w->path[n]; ++n) path[n] = w->path[n];
    return look(path, n, w->filter, w->recursive, 0, &left);
}
static u32 __stdcall watch(void *unused) {
    static Watch copy;
    static u16 path[ROOM];
    (void)unused;
    for (;;) {
        Sleep(PAUSE);
        for (u32 i = 0; i < WATCHES; ++i) {
            lock();
            copy = watches[i];
            unlock();
            if (!copy.event) continue;
            const u32 now = state_of(&copy, path);
            lock();
            Watch *w = watches + i;
            if (w->event == copy.event && w->serial == copy.serial && now != w->seen) {
                w->seen = now;
                if (w->reported) w->again = 1;
                else w->reported = 1, SetEvent(w->event);
            }
            unlock();
        }
    }
    return 0;
}

uintptr_t WIN(FindFirstChangeNotificationW, 12) FindFirstChangeNotificationW(const u16 *name, int recursive, u32 filter) {
    static u16 path[ROOM];
    Watch w = {.filter = filter, .recursive = recursive};
    if (!name || !*name || !filter || filter & ~KNOWN) return fail(87), UINTPTR_MAX;
    u32 n = GetFullPathNameW(name, ROOM, w.path, NULL);
    if (!n || n >= ROOM) return fail(n ? 206 : 3), UINTPTR_MAX;
    const u32 attributes = GetFileAttributesW(w.path);
    if (attributes == UINT32_MAX) return UINTPTR_MAX;
    if (!(attributes & 16)) return fail(267), UINTPTR_MAX; // ERROR_DIRECTORY
    while (n && (w.path[n - 1] == '\\' || w.path[n - 1] == '/')) w.path[--n] = 0;
    w.event = CreateEventW(NULL, 1, 0, NULL);
    if (!w.event) return UINTPTR_MAX;
    lock();
    w.seen = state_of(&w, path);
    Watch *slot = NULL;
    for (u32 i = 0; !slot && i < WATCHES; ++i)
        if (!watches[i].event) slot = watches + i;
    int started = slot && worker;
    if (slot && !worker) {
        uintptr_t thread = CreateThread(NULL, 0, watch, NULL, 0, NULL);
        if (thread) dispatch_close(thread), worker = started = 1;
    }
    if (started) w.serial = ++serials, *slot = w;
    unlock();
    if (started) return w.event;
    dispatch_close(w.event);
    return fail(8), UINTPTR_MAX;
}
uintptr_t WIN(FindFirstChangeNotificationA, 12) FindFirstChangeNotificationA(const char *name, int recursive, u32 filter) {
    u16 wide[ROOM];
    if (!name || !MultiByteToWideChar(0, 0, name, -1, wide, ROOM)) return fail(87), UINTPTR_MAX;
    return FindFirstChangeNotificationW(wide, recursive, filter);
}
static Watch *find_watch(uintptr_t handle) {
    for (u32 i = 0; handle && i < WATCHES; ++i)
        if (watches[i].event == handle) return watches + i;
    return NULL;
}
int WIN(FindNextChangeNotification, 4) FindNextChangeNotification(uintptr_t handle) {
    lock();
    Watch *w = find_watch(handle);
    if (w && w->again) w->again = 0; // stays set for what came in between
    else if (w) w->reported = 0, ResetEvent(handle);
    unlock();
    return w ? 1 : fail(6);
}
int WIN(FindCloseChangeNotification, 4) FindCloseChangeNotification(uintptr_t handle) {
    lock();
    Watch *w = find_watch(handle);
    if (w) w->event = 0;
    unlock();
    return w ? dispatch_close(handle) : fail(6);
}
