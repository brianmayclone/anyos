// SPDX-License-Identifier: MIT
// Window stations and desktops for both ABIs.
//
// WXE binds a process to the desktop it was started on. The loader fills in
// the session only for its owner. A program may create further stations and
// desktops, as a Chromium sandbox does, but they are names inside this
// process: windows appear on the visible desktop only, so no thread can move
// to another one. No handle grants compositor, clipboard or input privileges.
#include "dispatcher.h"
#include "window_station.h"
DISPATCH_IMPORT u32 __stdcall GetCurrentProcessId(void);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
extern int __stdcall ProcessIdToSessionId(u32, u32 *);
extern int __stdcall GetSecurityDescriptorDacl(const void *, int *, void **, int *);
extern int __stdcall IsValidAcl(void *);

enum {
    NAME = 128, LIST = 1024, STATIONS = 8, DESKTOPS = 32,
    CREATE_ONLY = 1, // CWF_CREATE_ONLY
    UOI_FLAGS = 1, UOI_NAME, UOI_TYPE, UOI_IO = 6,
};
typedef struct Object {
    struct Object *station; // NULL for a station
    u32 handles;            // 0 for a free entry
    int inherit;
    u32 bytes;              // of the access list, 0 without one
    u16 name[NAME];
    u32 label[WINDOW_LABEL / 4]; // all zero without one
    _Alignas(8) uint8_t list[LIST];
} Object;
typedef struct { u32 length; void *descriptor; int inherit; } Attributes;

static Object stations[STATIONS] = {{.handles = 1, .name = L"WinSta0"}};
static Object desktops[DESKTOPS] = {{.station = stations, .handles = 1, .name = L"Default"}};
static Object *current = stations;
static volatile int busy;

static void enter(void) {
    while (__atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void leave(void) { __atomic_store_n(&busy, 0, __ATOMIC_RELEASE); }
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static int finish(u32 error) {
    leave();
    return error ? fail(error) : 1;
}

static Object *object(uintptr_t handle, Object *table, unsigned count) {
    uintptr_t distance = handle - (uintptr_t)table;
    if (handle < (uintptr_t)table || distance >= count * sizeof *table || distance % sizeof *table) return NULL;
    Object *found = table + distance / sizeof *table;
    return found->handles ? found : NULL;
}
static Object *station(uintptr_t handle) { return object(handle, stations, STATIONS); }
static Object *desktop(uintptr_t handle) { return object(handle, desktops, DESKTOPS); }
static Object *any(uintptr_t handle) {
    Object *found = station(handle);
    return found ? found : desktop(handle);
}
static int same(const u16 *a, const u16 *b) {
    for (;; ++a, ++b) {
        u16 x = *a >= 'A' && *a <= 'Z' ? *a + 32 : *a, y = *b >= 'A' && *b <= 'Z' ? *b + 32 : *b;
        if (x != y) return 0;
        if (!x) return 1;
    }
}
static Object *named(Object *table, unsigned count, const Object *parent, const u16 *name) {
    for (unsigned i = 0; i < count; ++i)
        if (table[i].handles && table[i].station == parent && same(table[i].name, name)) return table + i;
    return NULL;
}
static unsigned number(u16 *out, u32 value) {
    unsigned n = 1;
    for (u32 rest = value; rest >>= 4;) ++n;
    for (unsigned i = n; i--; value >>= 4) out[i] = L"0123456789abcdef"[value & 15];
    return n;
}

static u32 create(Object *table, unsigned count, Object *parent, const u16 *name, u32 flags,
                  const Attributes *attributes, uintptr_t *out) {
    void *list = NULL;
    int present = 0, inferred;
    if (attributes && attributes->descriptor &&
        (!GetSecurityDescriptorDacl(attributes->descriptor, &present, &list, &inferred) ||
         (present && list && !IsValidAcl(list)))) return 1338;
    u32 bytes = present && list ? ((const u16 *)list)[1] : 0, length = 0;
    if (bytes > LIST) return 8;
    while (name[length]) {
        if (name[length] == '\\') return 161;
        if (++length == NAME) return 206;
    }
    Object *found = named(table, count, parent, name);
    if (found) {
        if (!parent && (flags & CREATE_ONLY)) return 183;
        ++found->handles;
    } else {
        for (unsigned i = 0; i < count && !found; ++i)
            if (!table[i].handles) found = table + i;
        if (!found) return 8;
        found->station = parent;
        found->handles = 1;
        found->inherit = attributes && attributes->inherit;
        found->bytes = bytes;
        __builtin_memcpy(found->name, name, 2 * length + 2);
        __builtin_memcpy(found->list, list, bytes);
    }
    *out = (uintptr_t)found;
    return 0;
}

uintptr_t WIN(GetProcessWindowStation, 0) GetProcessWindowStation(void) {
    u32 session;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &session)) return 0;
    return session ? (uintptr_t)current : (uintptr_t)fail(6);
}
int WIN(SetProcessWindowStation, 4) SetProcessWindowStation(uintptr_t handle) {
    enter();
    Object *found = station(handle);
    if (found) current = found;
    return finish(found ? 0 : 6);
}
uintptr_t WIN(CreateWindowStationW, 16) CreateWindowStationW(
    const u16 *name, u32 flags, u32 access, const Attributes *attributes) {
    (void)access;
    static u32 next;
    u16 made[32] = L"Service-0x0-";
    uintptr_t out = 0;
    if (flags & ~(u32)CREATE_ONLY) return fail(87);
    enter();
    if (!name || !*name) {
        // Windows names it after the sign-in. Here every one is a new station.
        unsigned end = 12 + number(made + 12, ++next);
        made[end] = '$';
        made[end + 1] = 0;
        name = made;
    }
    u32 error = create(stations, STATIONS, NULL, name, flags, attributes, &out);
    return finish(error) ? out : 0;
}
uintptr_t WIN(OpenWindowStationW, 12) OpenWindowStationW(const u16 *name, int inherit, u32 access) {
    (void)inherit, (void)access;
    if (!name) return fail(87);
    enter();
    Object *found = named(stations, STATIONS, NULL, name);
    if (found) ++found->handles;
    return finish(found ? 0 : 2) ? (uintptr_t)found : 0;
}
int WIN(CloseWindowStation, 4) CloseWindowStation(uintptr_t handle) {
    enter();
    Object *found = station(handle);
    u32 error = !found ? 6 : found->handles == 1 && found == current ? 170 : 0;
    if (!error && (found != stations || found->handles > 1) && !--found->handles)
        for (unsigned i = 0; i < DESKTOPS; ++i)
            if (desktops[i].station == found) desktops[i].handles = 0;
    return finish(error);
}

uintptr_t WIN(GetThreadDesktop, 4) GetThreadDesktop(u32 thread) {
    return thread ? (uintptr_t)desktops : (uintptr_t)fail(87);
}
// Only the visible desktop shows windows. Do not pretend that another one does.
int WIN(SetThreadDesktop, 4) SetThreadDesktop(uintptr_t handle) {
    Object *found = desktop(handle);
    return found == desktops || fail(found ? 50 : 6);
}
uintptr_t WIN(OpenInputDesktop, 12) OpenInputDesktop(u32 flags, int inherit, u32 access) {
    (void)flags, (void)inherit, (void)access;
    enter();
    ++desktops->handles;
    leave();
    return (uintptr_t)desktops;
}
uintptr_t WIN(CreateDesktopW, 24) CreateDesktopW(const u16 *name, const u16 *device, const void *mode,
                                                 u32 flags, u32 access, const Attributes *attributes) {
    (void)access;
    uintptr_t out = 0;
    if (!name || !*name || device || mode || (flags & ~1u)) return fail(87);
    enter();
    u32 error = create(desktops, DESKTOPS, current, name, 0, attributes, &out);
    return finish(error) ? out : 0;
}
uintptr_t WIN(OpenDesktopW, 16) OpenDesktopW(const u16 *name, u32 flags, int inherit, u32 access) {
    (void)flags, (void)inherit, (void)access;
    if (!name) return fail(87);
    enter();
    Object *found = named(desktops, DESKTOPS, current, name);
    if (found) ++found->handles;
    return finish(found ? 0 : 2) ? (uintptr_t)found : 0;
}
int WIN(CloseDesktop, 4) CloseDesktop(uintptr_t handle) {
    enter();
    Object *found = desktop(handle);
    // The desktop of the threads stays, like a handle of GetThreadDesktop.
    if (found && (found != desktops || found->handles > 1)) --found->handles;
    return finish(found ? 0 : 6);
}

// ---- ANSI forms
static const u16 *widen(const char *name, u16 out[NAME]) {
    if (!name) return NULL;
    if (!MultiByteToWideChar(0, 0, name, -1, out, NAME)) out[0] = 0;
    return out;
}
uintptr_t WIN(CreateWindowStationA, 16) CreateWindowStationA(
    const char *name, u32 flags, u32 access, const Attributes *attributes) {
    u16 wide[NAME];
    return CreateWindowStationW(widen(name, wide), flags, access, attributes);
}
uintptr_t WIN(OpenWindowStationA, 12) OpenWindowStationA(const char *name, int inherit, u32 access) {
    u16 wide[NAME];
    return OpenWindowStationW(widen(name, wide), inherit, access);
}
uintptr_t WIN(CreateDesktopA, 24) CreateDesktopA(const char *name, const char *device, const void *mode,
                                                 u32 flags, u32 access, const Attributes *attributes) {
    u16 wide[NAME];
    return device ? (uintptr_t)fail(87) : CreateDesktopW(widen(name, wide), NULL, mode, flags, access, attributes);
}
uintptr_t WIN(OpenDesktopA, 16) OpenDesktopA(const char *name, u32 flags, int inherit, u32 access) {
    u16 wide[NAME];
    return OpenDesktopW(widen(name, wide), flags, inherit, access);
}

// ---- Queries
static int query(uintptr_t handle, int index, void *out, u32 bytes, u32 *needed, u32 width) {
    Object *found = any(handle);
    if (!found || (found == stations && !GetProcessWindowStation())) return fail(6);
    u32 numbers[3] = {(u32)found->inherit, 0, found == stations}; // WSF_VISIBLE
    const u16 *text = NULL;
    u32 size = sizeof numbers;
    switch (index) {
    case UOI_FLAGS: break;
    case UOI_NAME: text = found->name; break;
    case UOI_TYPE: text = found->station ? L"Desktop" : L"WindowStation"; break;
    case UOI_IO:
        if (!found->station) return fail(87);
        numbers[0] = found == desktops;
        size = 4;
        break;
    default: return fail(87);
    }
    if (text)
        for (size = width; text[size / width - 1]; size += width) {}
    if (needed) *needed = size;
    if (!out || bytes < size) return fail(122);
    if (!text) {
        __builtin_memcpy(out, numbers, size);
        return 1;
    }
    for (u32 i = 0; i < size / width; ++i) {
        if (width == 2) ((u16 *)out)[i] = text[i];
        else ((char *)out)[i] = text[i] < 128 ? (char)text[i] : '?';
    }
    return 1;
}
int WIN(GetUserObjectInformationW, 20) GetUserObjectInformationW(
    uintptr_t handle, int index, void *out, u32 bytes, u32 *needed) {
    return query(handle, index, out, bytes, needed, 2);
}
int WIN(GetUserObjectInformationA, 20) GetUserObjectInformationA(
    uintptr_t handle, int index, void *out, u32 bytes, u32 *needed) {
    return query(handle, index, out, bytes, needed, 1);
}

// ---- Access lists. They describe an object, the kernel enforces the rest.
int wxe_window_object_list(uintptr_t handle, void *out, u32 capacity) {
    enter();
    Object *found = any(handle);
    int size = !found ? -1 : found->bytes > capacity ? 0 : (int)found->bytes;
    if (size > 0) __builtin_memcpy(out, found->list, (u32)size);
    leave();
    return size;
}
u32 wxe_window_object_restrict(uintptr_t handle, const void *list, u32 bytes) {
    if (bytes > LIST) return 8;
    enter();
    Object *found = any(handle);
    if (found) {
        found->bytes = bytes;
        __builtin_memcpy(found->list, list, bytes);
    }
    leave();
    return found ? 0 : 6;
}
// Nobody else can reach these objects, so a label restricts no access. It is
// kept for programs that lower it before they start a restricted child.
int wxe_window_object_label(uintptr_t handle, void *out) {
    enter();
    Object *found = any(handle);
    int size = !found ? -1 : found->label[0] ? WINDOW_LABEL : 0;
    if (size > 0) __builtin_memcpy(out, found->label, WINDOW_LABEL);
    leave();
    return size;
}
u32 wxe_window_object_set_label(uintptr_t handle, const void *list) {
    enter();
    Object *found = any(handle);
    if (found && list) __builtin_memcpy(found->label, list, WINDOW_LABEL);
    else if (found) __builtin_memset(found->label, 0, WINDOW_LABEL);
    leave();
    return found ? 0 : 6;
}
