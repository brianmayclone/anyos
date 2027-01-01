// SPDX-License-Identifier: MIT
// WXE service database. Both PE architectures see the same
// machine-wide registry view. No native anyOS service can be controlled.
#include "win32/dispatcher.h"
#include "win32/administrator.h"
typedef uintptr_t Handle;
#ifdef _M_IX86
static u32 WxeService(u32 op, Handle a, Handle b, Handle c) { return wxe_call(0x2c2, op, a, b, c); }
static int principal(u32 *out) { return wxe_call(0x2aa, U(out), 0, 0, 0) == 1; }
#else
DISPATCH_IMPORT u32 WxeService(u32, Handle, Handle, Handle);
DISPATCH_IMPORT int WxeCurrentPrincipal(u32 *);
#define principal WxeCurrentPrincipal
#endif
extern u16 wxe_uppercase(u16);
long __stdcall RegOpenKeyExW(Handle, const u16 *, u32, u32, Handle *);
long __stdcall RegQueryValueExW(Handle, const u16 *, u32 *, u32 *, void *, u32 *);
long __stdcall RegCloseKey(Handle);
DISPATCH_IMPORT Handle __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(Handle, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(Handle, u32, void *);

enum {
    DENIED = 5,
    BAD_HANDLE = 6,
    BAD_DATA = 13,
    UNSUPPORTED = 50,
    INVALID = 87,
    SMALL = 122,
    BAD_NAME = 123,
    BAD_LEVEL = 124,
    NO_DATABASE = 1065,
    NO_SERVICE = 1060,
    LOCKED = 1055,
    MARKED = 1072,
    QUERY_CONFIG = 1,
    QUERY_STATUS = 4,
    MANAGER = 1,
    SERVICE = 2,
    SLOTS = 64,
    MAX_NAME = 256,
};
static const u16 prefix[] = L"SYSTEM\\CurrentControlSet\\Services\\";
typedef struct {
    Handle id;
    u32 kind, access;
    u16 name[MAX_NAME + 1];
} Entry;
static Entry entries[SLOTS];
static u32 generation, lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static Handle publish(u32 kind, u32 access, const u16 *name) {
    enter();
    for (unsigned i = 0; i < SLOTS; i++) {
        Handle h = 0x5f000000u | (generation++ & 0xffffff);
        Entry *e = &entries[h % SLOTS];
        if (e->id)
            continue;
        e->id = h;
        e->kind = kind;
        e->access = access;
        unsigned n = 0;
        if (name)
            while (n < MAX_NAME && name[n]) {
                e->name[n] = name[n];
                n++;
            }
        e->name[n] = 0;
        leave();
        return h;
    }
    leave();
    return fail(4);
}
static int lookup(Handle h, u32 kind, u32 rights, u16 *name) {
    enter();
    Entry *e = &entries[h % SLOTS];
    u32 err = !h || e->id != h || e->kind != kind ? BAD_HANDLE : (e->access & rights) != rights ? DENIED : 0;
    if (!err && name)
        for (unsigned i = 0; (name[i] = e->name[i]); i++) {
        }
    leave();
    return err ? fail(err) : 1;
}
int WIN(CloseServiceHandle, 4) CloseServiceHandle(Handle h) {
    enter();
    Entry *e = &entries[h % SLOTS];
    int ok = h && e->id == h;
    if (ok)
        e->id = 0;
    leave();
    return ok ? 1 : fail(BAD_HANDLE);
}
static int equal(const u16 *a, const u16 *b) {
    while (*a && wxe_uppercase(*a) == wxe_uppercase(*b)) {
        a++;
        b++;
    }
    return *a == *b;
}
static int access_mask(u32 kind, u32 *mask, u32 acl) {
    u32 identity;
    if (!principal(&identity))
        return fail(DENIED);
    u32 all = kind == MANAGER ? 0xf003f : 0xf01ff;
    u32 read = kind == MANAGER ? 0x20014 : 0x2008d;
    // Others may start a service only if it has a list that says so. The right
    // to stop it opens a handle, but the kernel does not carry it out for them.
    u32 more = kind == MANAGER ? 1u : acl != UINT32_MAX ? 0x30u : 0u;
    u32 allowed = administrator(identity) ? all : read | more;
    allowed &= acl;
    u32 requested = *mask;
    u32 rights = requested & ~(0xf0000000u | 0x02000000u);
    if (requested & 0x02000000)
        rights |= allowed;
    if (requested & 0x10000000)
        rights |= all;
    if (requested & 0x20000000)
        rights |= kind == MANAGER ? 0x20009 : 0x20170;
    if (requested & 0x40000000)
        rights |= kind == MANAGER ? 0x20022 : 0x20002;
    if (requested & 0x80000000)
        rights |= read;
    if (rights & ~allowed)
        return fail(DENIED);
    *mask = rights;
    return 1;
}
Handle WIN(OpenSCManagerW, 12) OpenSCManagerW(const u16 *machine, const u16 *db, u32 access) {
    if (machine && *machine && !equal(machine, L".") && !equal(machine, L"localhost"))
        return fail(UNSUPPORTED);
    if (db && !equal(db, L"ServicesActive"))
        return fail(NO_DATABASE);
    if (!access_mask(MANAGER, &access, UINT32_MAX))
        return 0;
    return publish(MANAGER, access | 1, NULL);
}
typedef u16 ServicePath[sizeof prefix / 2 + MAX_NAME];
static int service_path(const u16 *name, ServicePath path) {
    unsigned n = 0;
    for (; prefix[n]; n++)
        path[n] = prefix[n];
    if (!name || !*name)
        return fail(BAD_NAME);
    for (unsigned i = 0; name[i]; i++) {
        if (i == MAX_NAME || name[i] == '\\' || name[i] == '/')
            return fail(BAD_NAME);
        path[n++] = name[i];
    }
    path[n] = 0;
    return 1;
}
enum { SC_START = 2, SC_QUERY, SC_CONTROL, SC_CONNECT, SC_READY,
       SC_STATUS, SC_POLL, SC_REPLY, SC_REQUEST = 11, NO_ACTIVE_SERVICE = 1062 };
static int active(const u16 *name) {
    u32 live[9];
    return !WxeService(SC_QUERY, (Handle)name, (Handle)live, 0) && live[1] != 1;
}
// A service that was deleted while it ran keeps its entry until it has
// stopped. The value has the name that Windows gives it.
static int marked(Handle key) {
    u32 kind, flag = 0, bytes = 4;
    return !RegQueryValueExW(key, L"DeleteFlag", NULL, &kind, &flag, &bytes) && kind == 4 && flag;
}
static int open_key(const u16 *name, u32 mode, Handle *key) {
    ServicePath path;
    if (!service_path(name, path))
        return 0;
    long err = RegOpenKeyExW(0x80000002u, path, 0, 0x100 | mode, key);
    if (!err && marked(*key) && !active(name)) {
        RegCloseKey(*key);
        err = 2;
    }
    return err ? fail(err == 2 ? NO_SERVICE : (u32)err) : 1;
}
static int service_key(const u16 *name, Handle *key) { return open_key(name, 1, key); }
static int number(Handle key, const u16 *name, u32 *out) {
    u32 kind, bytes = 4;
    long err = RegQueryValueExW(key, name, NULL, &kind, out, &bytes);
    if (err || kind != 4 || bytes != 4)
        return fail(err == 2 ? NO_SERVICE : BAD_DATA);
    return 1;
}
static int service_acl(Handle key, u32 *access);
long __stdcall RegDeleteKeyExW(Handle, const u16 *, u32, u32);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT Handle __stdcall CreateMutexW(const void *, int, const u16 *);
DISPATCH_IMPORT int __stdcall ReleaseMutex(Handle);
// An entry appears and goes in several steps, and the service, its installer
// and its uninstaller may be at it at the same time. One of them goes first.
static Handle hold_entries(void) {
    Handle mutex = CreateMutexW(NULL, 0, L"Global\\WxeServiceEntries");
    if (!mutex) return 0;
    u32 result = dispatch_wait(mutex, 30000);
    if (!result || result == 0x80) return mutex; // 0x80: its owner ended
    dispatch_close(mutex);
    return fail(LOCKED);
}
static void release_entries(Handle mutex) {
    u32 err = GetLastError();
    ReleaseMutex(mutex);
    dispatch_close(mutex);
    SetLastError(err);
}
// Remove the entry of a service that was deleted while it ran and has stopped.
// The caller holds the entries.
static void finish_removal(const u16 *name) {
    ServicePath path;
    Handle key;
    if (!service_path(name, path) || RegOpenKeyExW(0x80000002u, path, 0, 0x101, &key)) return;
    int over = marked(key) && !active(name);
    RegCloseKey(key);
    if (over) RegDeleteKeyExW(0x80000002u, path, 0x100, 0);
}
Handle WIN(OpenServiceW, 12) OpenServiceW(Handle manager, const u16 *name, u32 access) {
    Handle key;
    u32 type;
    if (!lookup(manager, MANAGER, 1, NULL) || !service_key(name, &key))
        return 0;
    u32 acl;
    int ok = number(key, L"Type", &type) && service_acl(key, &acl);
    RegCloseKey(key);
    if (!ok || !access_mask(SERVICE, &access, acl))
        return 0;
    return publish(SERVICE, access, name);
}
static int status(Handle h, u32 *out, u32 bytes, u32 *needed, u32 count) {
    u16 name[MAX_NAME + 1];
    if (!lookup(h, SERVICE, QUERY_STATUS, name))
        return 0;
    if (!needed)
        return fail(INVALID);
    if (bytes < count * 4) {
        *needed = count * 4;
        return fail(SMALL);
    }
    if (!out)
        return fail(INVALID);
    Handle key;
    if (!service_key(name, &key))
        return 0;
    u32 type;
    int ok = number(key, L"Type", &type);
    RegCloseKey(key);
    if (!ok)
        return 0;
    u32 live[9];
    u32 err = WxeService(SC_QUERY, (Handle)name, (Handle)live, 0);
    if (!err) {
        __builtin_memcpy(out, live, count * 4);
        return 1;
    }
    if (err != NO_ACTIVE_SERVICE)
        return fail(err);
    out[0] = type;
    out[1] = 1; // SERVICE_STOPPED
    for (unsigned i = 2; i < count; i++)
        out[i] = 0;
    return 1;
}
int WIN(QueryServiceStatusEx, 20)
    QueryServiceStatusEx(Handle h, u32 level, u32 *out, u32 bytes, u32 *needed) {
    return level ? fail(BAD_LEVEL) : status(h, out, bytes, needed, 9);
}
int WIN(QueryServiceStatus, 8) QueryServiceStatus(Handle h, u32 *out) {
    u32 needed;
    return status(h, out, 28, &needed, 7);
}

// ENUM_SERVICE_STATUSW and ENUM_SERVICE_STATUS_PROCESSW share their start.
// The strings follow the array, so a reply that does not fit in one call
// continues at the index in `resume`.
long __stdcall RegEnumKeyExW(Handle, u32, u16 *, u32 *, u32 *, u16 *, u32 *, void *);
typedef struct {
    u16 *name, *display;
    u32 status[9];
} EnumEntry;
// The name shown to people, which is the service name if there is no other.
static void display_name(Handle key, const u16 *name, u16 display[MAX_NAME + 1]) {
    u32 kind, size = 2 * (MAX_NAME + 1), n = 0;
    if (!RegQueryValueExW(key, L"DisplayName", NULL, &kind, display, &size) && kind == 1 && size >= 4 && !(size & 1)) {
        display[size / 2 - 1] = 0;
        return;
    }
    while ((display[n] = name[n])) ++n;
}
// Whether the list DependOnService of a service names `other`.
static int depends(Handle key, const u16 *other) {
    static const u16 label[] = L"DependOnService";
    u32 kind, size = 0;
    if (RegQueryValueExW(key, label, NULL, &kind, NULL, &size) || kind != 7 || size < 4 || size > 65536) return 0;
    u16 *list = HeapAlloc(GetProcessHeap(), 8, size + 4); // cleared, so the list always ends
    int found = 0;
    if (list && !RegQueryValueExW(key, label, NULL, &kind, list, &size) && kind == 7)
        for (const u16 *at = list; *at && !found; ++at) {
            found = equal(at, other);
            while (*at) ++at;
        }
    if (list) HeapFree(GetProcessHeap(), 0, list);
    return found;
}
// All services, those of `group`, or those that need the service `base`.
static int enumerate(u32 types, u32 states, unsigned char *out, u32 bytes, u32 *needed, u32 *returned,
                     u32 *resume, u32 words, const u16 *group, const u16 *base) {
    enum { MORE = 234, NO_MORE = 259 };
    if (!needed || !returned || !(types & 0x33f) || !(states & 3) || (states & ~3u))
        return fail(INVALID);
    Handle root = 0;
    ServicePath path;
    unsigned n = 0;
    for (; prefix[n + 1]; n++)
        path[n] = prefix[n];
    path[n] = 0;
    long err = RegOpenKeyExW(0x80000002u, path, 0, 0x109, &root);
    if (err && err != 2)
        return fail((u32)err);
    u32 stride = (2 * sizeof(u16 *) + words * 4 + sizeof(u16 *) - 1) & ~(u32)(sizeof(u16 *) - 1);
    u32 first = resume ? *resume : 0, head = 0, tail = out ? bytes & ~1u : 0, missing = 0, next = first;
    *returned = 0;
    for (u32 i = first; !err; i++) {
        u16 name[MAX_NAME + 1], display[MAX_NAME + 1], member[MAX_NAME + 1];
        u32 count = MAX_NAME + 1, kind, type, live[9] = {0};
        err = RegEnumKeyExW(root, i, name, &count, NULL, NULL, NULL, NULL);
        if (err)
            break;
        Handle key;
        if (!service_key(name, &key))
            continue;
        u32 member_size = sizeof member;
        int known = number(key, L"Type", &type);
        display_name(key, name, display);
        if (RegQueryValueExW(key, L"Group", NULL, &kind, member, &member_size) || kind != 1 || member_size < 2)
            member[0] = 0;
        else
            member[member_size / 2 - 1] = 0;
        int wanted = known && (type & types) && (!group || equal(group, member)) && (!base || depends(key, base));
        RegCloseKey(key);
        if (!wanted)
            continue;
        if (WxeService(SC_QUERY, (Handle)name, (Handle)live, 0)) {
            live[0] = type;
            live[1] = 1; // SERVICE_STOPPED
        }
        if (!(states & (live[1] == 1 ? 2 : 1)))
            continue;
        u32 a = 0, b = 0;
        while (name[a++]) {}
        while (display[b++]) {}
        u32 text = 2 * (a + b);
        if (missing || head + stride + text > tail) {
            if (!missing)
                next = i;
            missing += stride + text;
            continue;
        }
        EnumEntry *e = (EnumEntry *)(out + head);
        tail -= text;
        e->name = (u16 *)(out + tail);
        e->display = e->name + a;
        __builtin_memcpy(e->name, name, 2 * a);
        __builtin_memcpy(e->display, display, 2 * b);
        __builtin_memcpy(e->status, live, words * 4);
        head += stride;
        ++*returned;
    }
    if (root)
        RegCloseKey(root);
    *needed = missing;
    if (resume)
        *resume = missing ? next : 0;
    if (err && err != NO_MORE && err != 2)
        return fail((u32)err);
    return missing ? fail(MORE) : 1;
}
// Lengths count characters without the terminator, but it needs room too.
static int name_result(const u16 *name, u16 *out, u32 *units) {
    u32 n = 0, room = *units;
    while (name[n]) ++n;
    *units = n;
    if (!out || room <= n) return fail(SMALL);
    __builtin_memcpy(out, name, 2 * (n + 1));
    return 1;
}
int WIN(GetServiceDisplayNameW, 16) GetServiceDisplayNameW(Handle manager, const u16 *name, u16 *out, u32 *units) {
    Handle key;
    u32 type;
    u16 display[MAX_NAME + 1];
    if (!units) return fail(INVALID);
    if (!lookup(manager, MANAGER, 1, NULL) || !service_key(name, &key)) return 0;
    int ok = number(key, L"Type", &type);
    if (ok) display_name(key, name, display);
    RegCloseKey(key);
    return ok && name_result(display, out, units);
}
int WIN(GetServiceKeyNameW, 16) GetServiceKeyNameW(Handle manager, const u16 *display, u16 *out, u32 *units) {
    if (!units || !display) return fail(INVALID);
    if (!lookup(manager, MANAGER, 1, NULL)) return 0;
    if (!*display) return fail(BAD_NAME);
    Handle root, key;
    ServicePath path;
    u32 n = 0, type;
    for (; prefix[n + 1]; ++n) path[n] = prefix[n];
    path[n] = 0;
    long err = RegOpenKeyExW(0x80000002u, path, 0, 0x109, &root);
    if (err) return fail(err == 2 ? NO_SERVICE : (u32)err);
    int found = 0;
    u16 name[MAX_NAME + 1], text[MAX_NAME + 1];
    for (u32 i = 0; !found; ++i) {
        u32 count = MAX_NAME + 1;
        if (RegEnumKeyExW(root, i, name, &count, NULL, NULL, NULL, NULL)) break;
        if (!service_key(name, &key)) continue;
        if (number(key, L"Type", &type)) {
            display_name(key, name, text);
            found = equal(text, display);
        }
        RegCloseKey(key);
    }
    RegCloseKey(root);
    return found ? name_result(name, out, units) : fail(NO_SERVICE);
}
int WIN(EnumServicesStatusW, 32)
    EnumServicesStatusW(Handle manager, u32 types, u32 states, void *out, u32 bytes, u32 *needed,
                        u32 *returned, u32 *resume) {
    return lookup(manager, MANAGER, 4, NULL) &&
           enumerate(types, states, out, bytes, needed, returned, resume, 7, NULL, NULL);
}
int WIN(EnumDependentServicesW, 24)
    EnumDependentServicesW(Handle service, u32 states, void *out, u32 bytes, u32 *needed, u32 *returned) {
    u16 name[MAX_NAME + 1];
    return lookup(service, SERVICE, 8, name) &&
           enumerate(0x30, states, out, bytes, needed, returned, NULL, 7, NULL, name);
}
int WIN(EnumServicesStatusExW, 40)
    EnumServicesStatusExW(Handle manager, u32 level, u32 types, u32 states, void *out, u32 bytes, u32 *needed,
                          u32 *returned, u32 *resume, const u16 *group) {
    return level ? fail(BAD_LEVEL)
                 : lookup(manager, MANAGER, 4, NULL) &&
                       enumerate(types, states, out, bytes, needed, returned, resume, 9, group, NULL);
}

typedef struct {
    u32 type, start, error;
    u16 *binary, *group;
    u32 tag;
    u16 *dependencies, *account, *display;
} Config;
_Static_assert(sizeof(Config) == (sizeof(Handle) == 4 ? 36 : 64), "QUERY_SERVICE_CONFIGW");
enum { MAX_CONFIG = 8192 };

// Stage the complete reply before writing the caller's buffer. Offsets in
// the temporary allocation are rebased only after the size check succeeds.
static int config_text(Handle key, const u16 *label, u16 *storage, u32 *used, u16 **out, int multi) {
    u32 kind, bytes = MAX_CONFIG - *used;
    u16 *text = storage + *used / 2;
    long err = RegQueryValueExW(key, label, NULL, &kind, text, &bytes);
    if (err == 2) {
        *out = NULL;
        return 1;
    }
    if (err || (bytes & 1) || bytes < (multi ? 4u : 2u) || (multi ? kind != 7 : kind != 1 && kind != 2) ||
        text[bytes / 2 - 1] || (multi && text[bytes / 2 - 2]))
        return fail(BAD_DATA);
    *out = text;
    *used += bytes;
    return 1;
}
static u16 *rebase(u16 *field, Config *src, Config *dst) {
    return field ? (u16 *)((unsigned char *)dst + ((unsigned char *)field - (unsigned char *)src)) : NULL;
}
static int read_config(Handle key, Config *tmp, Config *out, u32 bytes, u32 *needed) {
    u32 used = sizeof(Config);
    u16 *storage = (u16 *)tmp;
    if (!number(key, L"Type", &tmp->type) || !number(key, L"Start", &tmp->start) ||
        !number(key, L"ErrorControl", &tmp->error) ||
        !config_text(key, L"ImagePath", storage, &used, &tmp->binary, 0) ||
        !config_text(key, L"Group", storage, &used, &tmp->group, 0) ||
        !config_text(key, L"DependOnService", storage, &used, &tmp->dependencies, 1) ||
        !config_text(key, L"ObjectName", storage, &used, &tmp->account, 0) ||
        !config_text(key, L"DisplayName", storage, &used, &tmp->display, 0))
        return 0;
    u32 kind, n = 4;
    long err = RegQueryValueExW(key, L"Tag", NULL, &kind, &tmp->tag, &n);
    if (err != 2 && (err || kind != 4 || n != 4))
        return fail(BAD_DATA);
    if (bytes < used) {
        *needed = used;
        return fail(SMALL);
    }
    if (!out)
        return fail(INVALID);
    if (tmp == out)
        return 1;
    tmp->binary = rebase(tmp->binary, tmp, out);
    tmp->group = rebase(tmp->group, tmp, out);
    tmp->dependencies = rebase(tmp->dependencies, tmp, out);
    tmp->account = rebase(tmp->account, tmp, out);
    tmp->display = rebase(tmp->display, tmp, out);
    __builtin_memcpy(out, tmp, used);
    return 1;
}
int WIN(QueryServiceConfigW, 16) QueryServiceConfigW(Handle h, Config *out, u32 bytes, u32 *needed) {
    u16 name[MAX_NAME + 1];
    if (!lookup(h, SERVICE, QUERY_CONFIG, name))
        return 0;
    if (!needed)
        return fail(INVALID);
    Handle key;
    if (!service_key(name, &key))
        return 0;
    Handle heap = GetProcessHeap();
    Config *tmp = HeapAlloc(heap, 8, MAX_CONFIG);
    int ok = tmp && read_config(key, tmp, out, bytes, needed);
    u32 err = tmp ? GetLastError() : 8;
    if (tmp)
        HeapFree(heap, 0, tmp);
    RegCloseKey(key);
    return ok ? 1 : fail(err);
}

long __stdcall RegCreateKeyExW(Handle, const u16 *, u32, u16 *, u32, u32, void *, Handle *, u32 *);
long __stdcall RegSetValueExW(Handle, const u16 *, u32, u32, const void *, u32);

static u32 length(const u16 *s, u32 limit) {
    u32 n = 0;
    while (n < limit && s[n])
        ++n;
    return n;
}
static long text_value(Handle key, const u16 *name, u32 kind, const u16 *s) {
    return RegSetValueExW(key, name, 0, kind, s, 2 * (length(s, MAX_CONFIG / 2) + 1));
}
static long dword(Handle key, const u16 *name, u32 value) {
    return RegSetValueExW(key, name, 0, 4, &value, sizeof value);
}

// The names in a list of dependencies, with both terminators, or 0. Groups,
// marked with a plus sign, have no order here.
static u32 dependency_units(const u16 *list) {
    u32 n = 0;
    while (list[n]) {
        ServicePath path;
        if (list[n] == '+') return (u32)fail(UNSUPPORTED);
        if (!service_path(list + n, path)) return 0;
        n += length(list + n, MAX_NAME + 1) + 1;
        if (n > MAX_CONFIG / 4) return (u32)fail(INVALID);
    }
    return n + 1;
}

// Drivers of the kernel and of a file system. They only have an entry.
static int driver(u32 type) { return type == 1 || type == 2; }

// Install executable WXE services in the existing machine hive. The
// native anyOS service manager and its accounts are never modified.
static Handle create_entry(Handle manager, const u16 *name, const u16 *display, u32 access, u32 type, u32 start,
                           u32 error, const u16 *binary, const u16 *group, u32 *tag, const u16 *dependencies,
                           const u16 *account, const u16 *password) {
    ServicePath path;
    if (!lookup(manager, MANAGER, 2, NULL) || !service_path(name, path) ||
        !access_mask(SERVICE, &access, UINT32_MAX))
        return 0;
    if (!binary || !*binary || (start < 2 && !driver(type)) || start > 4 || error > 3)
        return fail(INVALID);
    if ((type != 16 && !driver(type)) || tag || password)
        return fail(UNSUPPORTED);
    u32 needs = dependencies && *dependencies ? dependency_units(dependencies) : 0;
    if (dependencies && *dependencies && !needs) return 0;
    if (account && *account && !equal(account, L"LocalSystem"))
        return fail(1057); // ERROR_INVALID_SERVICE_ACCOUNT
    if (!display || !*display)
        display = name;
    if (!group || !*group)
        group = NULL;
    u32 title = length(display, 257), load_group = group ? length(group, 257) : 0;
    u32 chars = length(binary, MAX_CONFIG / 2) + title + load_group + (group ? 3 : 2) + needs;
    if (title > 256 || load_group > 256 || 64 + 2 * chars + sizeof(L"LocalSystem") > MAX_CONFIG)
        return fail(INVALID);

    finish_removal(name);
    Handle key;
    u32 disposition;
    long err = RegCreateKeyExW(0x80000002u, path, 0, NULL, 0, 0x103, NULL, &key, &disposition);
    if (err)
        return fail(err);
    if (disposition != 1) {
        int ends = marked(key);
        RegCloseKey(key);
        return fail(ends ? MARKED : 1073); // Never overwrite an existing registration.
    }
    // Reserve the handle before committing. OpenServiceW requires Type,
    // so publish it last and roll back only the key created by this call.
    Handle h = publish(SERVICE, access, name);
    if (!h)
        err = GetLastError();
    if (!err)
        err = text_value(key, L"ImagePath", 2, binary);
    if (!err)
        err = text_value(key, L"DisplayName", 1, display);
    if (!err && !driver(type))
        err = text_value(key, L"ObjectName", 1, L"LocalSystem");
    if (!err && group)
        err = text_value(key, L"Group", 1, group);
    if (!err && needs)
        err = RegSetValueExW(key, L"DependOnService", 0, 7, dependencies, 2 * needs);
    if (!err)
        err = dword(key, L"Start", start);
    if (!err)
        err = dword(key, L"ErrorControl", error);
    if (!err)
        err = dword(key, L"Type", type);
    RegCloseKey(key);
    if (err) {
        if (h)
            CloseServiceHandle(h);
        RegDeleteKeyExW(0x80000002u, path, 0x100, 0);
        return fail(err);
    }
    return h;
}
Handle WIN(CreateServiceW, 52)
CreateServiceW(Handle manager, const u16 *name, const u16 *display, u32 access, u32 type,
               u32 start, u32 error, const u16 *binary, const u16 *group, u32 *tag,
               const u16 *dependencies, const u16 *account, const u16 *password) {
    if (!lookup(manager, MANAGER, 2, NULL)) return 0; // Without the right there is nothing to wait for.
    Handle held = hold_entries();
    if (!held) return 0;
    Handle h = create_entry(manager, name, display, access, type, start, error, binary, group, tag, dependencies, account,
                            password);
    release_entries(held);
    return h;
}

long __stdcall RegDeleteValueW(Handle, const u16 *);
// Only what is given changes. A running service sees it at its next start.
int WIN(ChangeServiceConfigW, 44)
ChangeServiceConfigW(Handle h, u32 type, u32 start, u32 error, const u16 *binary, const u16 *group, u32 *tag,
                     const u16 *dependencies, const u16 *account, const u16 *password, const u16 *display) {
    const u32 KEEP = UINT32_MAX;
    u16 name[MAX_NAME + 1];
    if (!lookup(h, SERVICE, 2, name)) return 0;
    if ((start != KEEP && start > 4) || (error != KEEP && error > 3) || (binary && !*binary))
        return fail(INVALID);
    if ((type != KEEP && type != 16 && !driver(type)) || tag || (password && *password)) return fail(UNSUPPORTED);
    if (account && !equal(account, L"LocalSystem")) return fail(1057);
    if ((binary && length(binary, MAX_CONFIG / 4) == MAX_CONFIG / 4) || (group && length(group, 257) > 256) ||
        (display && length(display, 257) > 256))
        return fail(INVALID);
    u32 needs = dependencies && *dependencies ? dependency_units(dependencies) : 0;
    if (dependencies && *dependencies && !needs) return 0;
    Handle key;
    if (!open_key(name, 3, &key)) return 0;
    u32 now;
    long err = marked(key) ? MARKED : !number(key, L"Type", &now) ? (long)GetLastError() : 0;
    // Neither kind turns into the other, and only a driver starts with the system.
    if (!err && type != KEEP && driver(type) != driver(now)) err = INVALID;
    if (!err && start != KEEP && start < 2 && !driver(now)) err = INVALID;
    if (!err && type != KEEP && type != now) err = dword(key, L"Type", type);
    if (!err && start != KEEP) err = dword(key, L"Start", start);
    if (!err && error != KEEP) err = dword(key, L"ErrorControl", error);
    if (!err && binary) err = text_value(key, L"ImagePath", 2, binary);
    if (!err && display) err = text_value(key, L"DisplayName", 1, *display ? display : name);
    if (!err && group && *group) err = text_value(key, L"Group", 1, group);
    if (!err && group && !*group && (err = RegDeleteValueW(key, L"Group")) == 2) err = 0;
    if (!err && needs) err = RegSetValueExW(key, L"DependOnService", 0, 7, dependencies, 2 * needs);
    if (!err && dependencies && !needs && (err = RegDeleteValueW(key, L"DependOnService")) == 2) err = 0;
    RegCloseKey(key);
    return err ? fail((u32)err) : 1;
}

static int delete_entry(Handle h) {
    u16 name[MAX_NAME + 1];
    ServicePath path;
    Handle key;
    if (!lookup(h, SERVICE, 0x10000, name) || !service_path(name, path) || !open_key(name, 3, &key)) return 0;
    long err = marked(key) ? MARKED : 0;
    int later = !err && active(name);
    if (later) err = dword(key, L"DeleteFlag", 1);
    RegCloseKey(key);
    if (later && !err) finish_removal(name); // It may have stopped meanwhile.
    if (!later && !err) err = RegDeleteKeyExW(0x80000002u, path, 0x100, 0);
    return err ? fail((u32)err) : 1;
}
int WIN(DeleteService, 4) DeleteService(Handle h) {
    if (!lookup(h, SERVICE, 0x10000, NULL)) return 0;
    Handle held = hold_entries();
    if (!held) return 0;
    int ok = delete_entry(h);
    release_entries(held);
    return ok;
}

#include "win32/service_config.h"
#include "win32/service_dispatch.h"
