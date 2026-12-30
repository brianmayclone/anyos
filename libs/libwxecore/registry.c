// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ registry. Handles are process local. Keys and typed
// values live in the WXE filesystem, never in the host registry.
#include "win32/administrator.h"
#include <stdint.h>
#include <stddef.h>
typedef uint16_t Unit;
typedef uintptr_t Handle;
#ifdef _M_IX86
#include "win32/runtime.h"
#define API(name, n) WIN(name, n)
#define OS __stdcall
#define DECLARE __stdcall

#else
#define API(name, n) __declspec(dllexport)
#define OS __declspec(dllimport)
#define DECLARE __declspec(dllexport)
OS int WxeCurrentPrincipal(unsigned *);
#endif
int __stdcall GetVersionExW(unsigned *);
extern Unit wxe_uppercase(Unit);
OS Handle GetProcessHeap(void);
OS void *HeapAlloc(Handle, unsigned, size_t);
OS int HeapFree(Handle, unsigned, void *);
OS unsigned GetLastError(void);
OS unsigned ExpandEnvironmentStringsW(const Unit *, Unit *, unsigned);
OS unsigned GetCurrentProcessId(void);
OS unsigned GetFileAttributesW(const Unit *);
OS int GetFileAttributesExW(const Unit *, unsigned, void *);
OS Handle FindFirstFileW(const Unit *, void *);
OS int FindNextFileW(Handle, void *);
OS int FindClose(Handle);
OS int CreateDirectoryW(const Unit *, const void *);
OS Handle CreateFileW(const Unit *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
OS int ReadFile(Handle, void *, unsigned, unsigned *, void *);
OS int WriteFile(Handle, const void *, unsigned, unsigned *, void *);
OS int GetFileSizeEx(Handle, uint64_t *);
OS int CloseHandle(Handle);
OS int FlushFileBuffers(Handle);
OS int DeleteFileW(const Unit *);
OS int RemoveDirectoryW(const Unit *);
OS int MoveFileExW(const Unit *, const Unit *, unsigned);
OS unsigned GetTempFileNameW(const Unit *, const Unit *, unsigned, Unit *);

enum {
    MISSING = 2,
    PATH_NOT_FOUND = 3,
    DENIED = 5,
    INVALID_HANDLE = 6,
    CORRUPT = 13,
    UNSUPPORTED = 50,
    INVALID = 87,
    TOO_LONG = 206,
    MORE = 234,
    ACCESS_QUERY = 1,
    ACCESS_SET = 2,
    ACCESS_CREATE = 4,
    ACCESS_ENUMERATE = 8,
    ACCESS_NOTIFY = 16,
    VIEW_64 = 0x100,
    VIEW_32 = 0x200,
    BASE = 0x53000000,
    MAX_PATH_UNITS = 480,
    PAGE_KEYS = 64,
    PAGES = 1024,
    SLOTS = PAGES * PAGE_KEYS,
    // Handles are multiples of four as in Windows, which ignores the two low
    // bits. App-V clears them before it looks up the name of a key.
    STEP = 4,
    HANDLES = SLOTS * STEP, // Leaves 64 generations per handle value.
    LIMIT = 1024 * 1024
};
#define MACHINE 0x80000002u
#define USER 0x80000001u

typedef struct {
    Unit path[MAX_PATH_UNITS];
    unsigned root, access, view;
    int system, temporary, package;
    unsigned tags; // set and read by the owner of the handle
    int redirected_class; // implicit Wow6432Node below user Classes
    int legacy; // query-only view of a pre-redirection PE32 server
    int classes; // opened below HKEY_CLASSES_ROOT
} Key;
typedef struct {
    unsigned id, generation;
    Key key;
} KeySlot;

// Keep the first page in the process image. Larger clients allocate more
// pages on demand. Published pages stay put until process exit so a racing
// lookup/close only needs to synchronize access to its own slot.
static KeySlot initial[PAGE_KEYS];
static KeySlot *pages[PAGES] = {initial};
static unsigned used[PAGES]; // Open keys, so that a search skips full pages.
static unsigned sequence;

static KeySlot *page_at(unsigned page, int create) {
    KeySlot *slots = __atomic_load_n(&pages[page], __ATOMIC_ACQUIRE);
    if (!slots && create) {
        Handle heap = GetProcessHeap();
        KeySlot *fresh = HeapAlloc(heap, 8, sizeof(initial)); // HEAP_ZERO_MEMORY
        if (!fresh)
            return NULL;
        if (__atomic_compare_exchange_n(&pages[page], &slots, fresh, 0, __ATOMIC_ACQ_REL,
                                        __ATOMIC_ACQUIRE))
            return fresh;
        HeapFree(heap, 0, fresh);
    }
    return slots;
}

static KeySlot *handle_slot(Handle h) {
    if (h < BASE || h >= BASE + 0x1000000)
        return NULL;
    unsigned index = (unsigned)(h % HANDLES) / STEP;
    KeySlot *page = page_at(index / PAGE_KEYS, 0);
    return page ? page + index % PAGE_KEYS : NULL;
}

// UNICODE_STRING and OBJECT_ATTRIBUTES
typedef struct {
    uint16_t length, capacity;
    const Unit *buffer;
} NtKeyString;
typedef struct {
    unsigned length;
    Handle root;
    const NtKeyString *name;
    unsigned flags;
    void *security, *qos;
} NtKeyAttributes;
// The registry functions of Advapi32 stand on those of ntdll. On Win64 the
// calls take the way through its exports, where a program may place a hook.
#ifdef _WIN64
#define NTDLL __declspec(dllimport)
#else
#define NTDLL DECLARE
#endif
unsigned NTDLL NtOpenKeyEx(Handle *, unsigned, const NtKeyAttributes *, unsigned);
unsigned NTDLL NtCreateKey(Handle *, unsigned, const NtKeyAttributes *, unsigned, const NtKeyString *, unsigned,
                               unsigned *);
unsigned NTDLL NtClose(Handle);
unsigned NTDLL NtDeleteKey(Handle);
unsigned __stdcall RtlNtStatusToDosError(unsigned);
static long key_error(unsigned status) { return (long)RtlNtStatusToDosError(status); }

static int principal(unsigned *out) {
    unsigned value = 0;
#ifdef _M_IX86
    if (!wxe_call(0x2aa, U(&value), 0, 0, 0))
        return 0;
#else
    if (!WxeCurrentPrincipal(&value))
        return 0;
#endif
    *out = value & 0xffff;
    return 1;
}
static unsigned root_id(Handle key) {
    unsigned id = (unsigned)key;
    if (key != id && key != (Handle)(int32_t)id)
        return 0;
    return id >= 0x80000000u && id <= 0x80000006u ? id : 0;
}
static void copy(void *dst, const void *src, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((uint8_t *)dst)[i] = ((const uint8_t *)src)[i];
}
static int lookup(Handle h, Key *out) {
    if (root_id(h)) {
        for (unsigned i = 0; i < MAX_PATH_UNITS; i++)
            out->path[i] = 0;
        out->root = (unsigned)h;
        out->access = ~0u;
        out->view = sizeof(Handle) == 8 ? VIEW_64 : VIEW_32;
        out->path[0] = 0;
        out->system = out->temporary = out->package = 0;
        out->tags = 0;
        out->redirected_class = out->legacy = out->classes = 0;
        return 0;
    }
    KeySlot *slot = handle_slot(h);
    if (!slot)
        return INVALID_HANDLE;
    h &= ~(Handle)(STEP - 1);
    unsigned expected = (unsigned)h;
    while (
        !__atomic_compare_exchange_n(&slot->id, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {
        if (expected != 1)
            return INVALID_HANDLE;
        expected = (unsigned)h;
        __asm__ volatile("pause");
    }
    copy(out, &slot->key, sizeof *out);
    __atomic_store_n(&slot->id, (unsigned)h, __ATOMIC_RELEASE);
    return 0;
}
static void app_count(const Unit *path, int change);
static int publish(const Key *key, Handle *out) {
    // One immutable starting offset per scan. Two concurrent publishers
    // must not take alternate numbers from a shared counter and miss holes.
    unsigned start = __atomic_fetch_add(&sequence, 1, __ATOMIC_RELAXED);
    for (unsigned p = 0; p < PAGES; p++) {
        if (__atomic_load_n(&used[p], __ATOMIC_RELAXED) >= PAGE_KEYS)
            continue;
        KeySlot *page = page_at(p, 1);
        if (!page)
            return 8; // ERROR_NOT_ENOUGH_MEMORY
        for (unsigned n = 0; n < PAGE_KEYS; n++) {
            unsigned index = (start + n) % PAGE_KEYS;
            KeySlot *slot = page + index;
            unsigned expected = 0;
            if (!__atomic_compare_exchange_n(&slot->id, &expected, 1, 0, __ATOMIC_ACQUIRE,
                                             __ATOMIC_RELAXED))
                continue;
            unsigned id = BASE + slot->generation + (p * PAGE_KEYS + index) * STEP;
            slot->generation = (slot->generation + HANDLES) & 0xffffff;
            __atomic_fetch_add(&used[p], 1, __ATOMIC_RELAXED);
            copy(&slot->key, key, sizeof *key);
            __atomic_store_n(&slot->id, id, __ATOMIC_RELEASE);
            app_count(key->path, 1);
            *out = id;
            return 0;
        }
    }
    return 4;
}
static void tell_change(const Unit *, unsigned);
static void end_watches(Handle);
#ifndef _M_IX86
#define TRANSACTION_KEY 0x6100000000ull
static long transaction_close_key(Handle);
static long transaction_set(Handle, const Unit *, unsigned, const void *, unsigned);
static long transaction_query(Handle, const Unit *, unsigned *, void *, unsigned *);
#endif
static void close_cursors(Handle, const Unit *, int);
// Every change of a key's contents ends the enumerations that list it.
static void changed(const Unit *path, unsigned change) {
    close_cursors(0, path, 0);
    tell_change(path, change);
}
long API(RegCloseKey, 4) RegCloseKey(Handle h) {
#ifndef _M_IX86
    if ((h & ~0xffffffull) == TRANSACTION_KEY) return transaction_close_key(h);
#endif
    if (root_id(h))
        return 0;
    return handle_slot(h) ? key_error(NtClose(h)) : INVALID_HANDLE;
}
static long close_key(Handle h) {
    KeySlot *slot = handle_slot(h);
    if (!slot)
        return INVALID_HANDLE;
    h &= ~(Handle)(STEP - 1);
    unsigned expected = (unsigned)h;
    while (!__atomic_compare_exchange_n(&slot->id, &expected, 1, 0, __ATOMIC_ACQUIRE,
                                        __ATOMIC_RELAXED)) {
        if (expected != 1)
            return INVALID_HANDLE;
        expected = (unsigned)h;
        __asm__ volatile("pause");
    }
    Unit path[48]; // enough for the name of the hive
    copy(path, slot->key.path, sizeof path - sizeof(Unit));
    path[47] = 0;
    __atomic_store_n(&slot->id, 0, __ATOMIC_RELEASE);
    __atomic_fetch_sub(&used[(h % HANDLES) / STEP / PAGE_KEYS], 1, __ATOMIC_RELAXED);
    close_cursors(h, NULL, 0);
    end_watches(h);
    app_count(path, -1);
    return 0;
}

static int equal(const Unit *a, const Unit *b) {
    while (*a && wxe_uppercase(*a) == wxe_uppercase(*b)) {
        a++;
        b++;
    }
    return *a == *b;
}
// Temporary keys share the disk key namespace but keep all bytes in the
// boot hive. K directories in this hive mirror persistent ancestors. T marks
// the first volatile child so enumeration never exposes a mirror directory.
static const Unit disk_root[] = L"C:\\Windows\\WXERegistry";
static const Unit ram_root[] = L"C:\\Windows\\WXEVolatile";
_Static_assert(sizeof(disk_root) == sizeof(ram_root), "registry root lengths");
enum { ROOT_UNITS = sizeof(disk_root) / sizeof(Unit) - 1, VOLATILE = 2 };

#include "registry_app.h"

// WIN32_FIND_DATAW has no pointer-sized fields.
struct FindData {
    unsigned attributes, created[2], accessed[2], written[2], high, low, reserved[2];
    Unit name[260], alternate[14];
};
_Static_assert(sizeof(FindData) == 592, "WIN32_FIND_DATAW");
static int app_next(Handle search, FindData *data) {
    app_lock();
    unsigned i = (unsigned)(search - APP_FIND);
    App *a = apps + app_finds[i].app;
    int found = 0;
    if (a->store) {
        if (!a->held++) WaitForSingleObject(a->mutex, ~0u);
        const AppNode *node = app_at(a, app_finds[i].node);
        if (app_finds[i].next < node->count) {
            const AppEntry *e = (AppEntry *)app_at(a, node->entries) + app_finds[i].next++;
            const uint8_t *name = app_at(a, e->name);
            const unsigned *written = node->written;
            unsigned n = 0;
            int directory = *name == 'K' || *name == 'T';
            if (directory) written = ((AppNode *)app_at(a, e->ref))->written;
            data->attributes = directory ? 16 : 0x80;
            copy(data->written, written, sizeof data->written);
            data->high = 0;
            data->low = directory ? 0 : e->size;
            for (; name[n] && n < 259; ++n) data->name[n] = name[n];
            data->name[n] = 0;
            found = 1;
        }
        if (!--a->held) ReleaseMutex(a->mutex);
    }
    app_unlock();
    if (!found) SetLastError(18); // ERROR_NO_MORE_FILES
    return found;
}

#include "registry_store.h"
#include "registry_hardware.h"

// Keys of the system itself. Key.system is the index here plus one, or a key
// of registry_hardware.h.
static const struct {
    const Unit *path, *names[4];
} system_keys[] = {
    {L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
     {L"CurrentMajorVersionNumber", L"CurrentMinorVersionNumber", L"CurrentBuild", L"CurrentBuildNumber"}},
    // The number of the control set behind CurrentControlSet
    {L"SYSTEM\\Select", {L"Current", L"Default", L"Failed", L"LastKnownGood"}},
};
static int system_key(const Unit *name) {
    for (unsigned i = 0; i < sizeof system_keys / sizeof *system_keys; ++i)
        if (equal(name, system_keys[i].path)) return (int)i + 1;
    return 0;
}
static int system_value(int system, const Unit *name, unsigned *type, void *data, unsigned *bytes) {
    unsigned info[71], n, kind;
    info[0] = sizeof info;
    if (!GetVersionExW(info))
        return INVALID;
    const void *value;
    Unit digits[11], text[HARDWARE_TEXT];
    if (system >= HARDWARE) {
        if (!(n = hardware_value(system, name, &kind, text))) return MISSING;
        value = text;
        n = kind == 4 ? 4 : 2 * (n + 1);
    } else if (system == 2) {
        unsigned i = 0;
        while (i < 4 && !equal(name, system_keys[1].names[i])) ++i;
        if (i == 4) return MISSING;
        info[0] = i != 2; // There is one set, and it has not failed.
        value = info;
        n = 4;
        kind = 4;
    } else if (equal(name, L"CurrentMajorVersionNumber") || equal(name, L"CurrentMinorVersionNumber")) {
        value = info + (equal(name, L"CurrentMajorVersionNumber") ? 1 : 2);
        n = 4;
        kind = 4;
    } else if (equal(name, L"CurrentBuild") || equal(name, L"CurrentBuildNumber")) {
        unsigned index = 10, v = info[3];
        digits[index] = 0;
        do {
            digits[--index] = '0' + v % 10;
            v /= 10;
        } while (v);
        value = digits + index;
        n = 2 * (11 - index);
        kind = 1;
    } else
        return MISSING;
    if (type)
        *type = kind;
    unsigned cap = data ? *bytes : 0;
    if (bytes)
        *bytes = n;
    if (data && cap < n)
        return MORE;
    if (data)
        copy(data, value, n);
    return 0;
}

static int append(Unit *dst, unsigned *pos, Unit c) {
    if (*pos >= MAX_PATH_UNITS - 1)
        return TOO_LONG;
    dst[(*pos)++] = c;
    dst[*pos] = 0;
    return 0;
}
static int hex(Unit *path, unsigned *pos, unsigned n, unsigned digits) {
    for (unsigned j = digits; j; j--)
        if (append(path, pos, "0123456789ABCDEF"[(n >> (4 * (j - 1))) & 15]))
            return TOO_LONG;
    return 0;
}
static int plain(Unit c) {
    return (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
}
// Escape punctuation, separators and trailing dots before touching the
// filesystem. Key and value names occupy disjoint namespaces. A name that
// would exceed a file name this way uses the shorter !XX for Latin-1.
static int component(Unit *path, unsigned *pos, const Unit **src, int value) {
    unsigned start = *pos;
    if (append(path, pos, '\\') || append(path, pos, value ? 'V' : 'K'))
        return TOO_LONG;
    unsigned length = 2;
    for (const Unit *s = *src; *s && (value || *s != '\\') && length <= 250; ++s)
        length += plain(wxe_uppercase(*s)) ? 1 : 5;
    int dense = length > 250;
    while (**src && (value || **src != '\\')) {
        Unit c = wxe_uppercase(*(*src)++);
        if (plain(c)) {
            if (append(path, pos, c))
                return TOO_LONG;
        } else if (dense && c < 256) {
            if (append(path, pos, '!') || hex(path, pos, c, 2))
                return TOO_LONG;
        } else if (append(path, pos, '~') || hex(path, pos, c, 4))
            return TOO_LONG;
        if (*pos - start > 250)
            return TOO_LONG;
    }
    return 0;
}
// Paths compare in capitals, but a key or value keeps the spelling of the
// name that created it. Put it into the last component, just behind its
// marker, before the storage makes the entry, and take it back afterwards.
static void spell(Unit *part, const Unit *name) {
    while (*part && *part != '\\') {
        if (*part == '~') part += 5;
        else if (*part == '!') part += 3;
        else {
            if (*name >= 'a' && *name <= 'z') *part |= 0x20;
            ++part;
        }
        ++name;
    }
}
static void unspell(Unit *part) {
    for (; *part; ++part)
        if (*part >= 'a' && *part <= 'z') *part &= ~0x20;
}
static int directory(Unit *path) {
    if (key_mkdir(path))
        return 0;
    unsigned error = GetLastError();
    if (error != 183)
        return error ? (int)error : DENIED;
    unsigned attr = key_attributes(path);
    return attr != ~0u && (attr & 16) ? 0 : DENIED;
}

static int is_directory(const Unit *path) {
    unsigned attr = key_attributes(path);
    return attr != ~0u && (attr & 16);
}

static int mirror_parents(Unit *path, unsigned marker) {
    for (unsigned i = ROOT_UNITS + 1; i < marker; ++i) {
        if (path[i] != '\\')
            continue;
        path[i] = 0;
        int err = directory(path);
        path[i] = '\\';
        if (err)
            return err;
    }
    return 0;
}

// Returns the disposition for just this component. The storage of an
// existing key is unchanged even if the caller requests a different type.
static int key_component(Key *key, unsigned marker, const Unit *name, int create, unsigned *disposition) {
    Unit *path = key->path;
    *disposition = 2;
    if (is_directory(path))
        return 0;
    if (!key->temporary) {
        copy(path, ram_root, ROOT_UNITS * sizeof(Unit));
        path[marker] = 'T';
        if (volatile_key(path)) {
            key->temporary = 1;
            return 0;
        }
        if (create == VOLATILE) {
            int err = mirror_parents(path, marker);
            if (err)
                return err;
            key->temporary = 1;
        } else {
            copy(path, disk_root, ROOT_UNITS * sizeof(Unit));
            path[marker] = 'K';
        }
    }
    if (!create)
        return MISSING;
    if (key->temporary && create != VOLATILE)
        return 1021; // ERROR_CHILD_MUST_BE_VOLATILE
    // The volatile hive of the system tells capitals from small letters.
    if (!key->temporary || in_app(path)) spell(path + marker + 1, name);
    int made = key_mkdir(path);
    unspell(path + marker + 1);
    if (made) {
        changed(path, 1);
        *disposition = 1;
        return 0;
    }
    unsigned error = GetLastError();
    return error == 183 && is_directory(path) ? 0 : (error ? (int)error : DENIED);
}

// HKLM\Software\Wow6432Node and HKLM\Software\Classes\Wow6432Node name the
// 32-bit view. Continue the walk there, from either view, as Windows does.
// Returns -1 when the component is an ordinary key.
static int wow64_node(Key *key, unsigned end, const Unit **name, int create) {
    static const Unit node[] = L"WOW6432NODE";
    enum { UNITS = sizeof node / sizeof(Unit) - 1 };
    const Unit *below = key->path + ROOT_UNITS + 10;
    if (key->root != MACHINE || key->temporary ||
        (!equal(below, L"\\KSOFTWARE") && !equal(below, L"\\KSOFTWARE\\KCLASSES")))
        return -1;
    for (unsigned i = 0; i < UNITS; ++i)
        if (wxe_uppercase((*name)[i]) != node[i])
            return -1;
    if ((*name)[UNITS] && (*name)[UNITS] != '\\')
        return -1;
    *name += UNITS;
    key->path[ROOT_UNITS + 9] = '3';
    key->view = VIEW_32;
    if (!create)
        return is_directory(key->path) ? 0 : MISSING;
    int err = mirror_parents(key->path, end);
    return err ? err : directory(key->path);
}

// HKLM\SYSTEM\ControlSet001 and CurrentControlSet are the same key. Windows
// makes the second a link to the first.
static void control_set(const Key *key, const Unit **name) {
    static const Unit set[] = L"CONTROLSET001", current[] = L"CurrentControlSet";
    enum { UNITS = sizeof set / sizeof(Unit) - 1 };
    if (key->root != MACHINE || !equal(key->path + ROOT_UNITS + 10, L"\\KSYSTEM")) return;
    for (unsigned i = 0; i < UNITS; ++i)
        if (wxe_uppercase((*name)[i]) != set[i]) return;
    if (!(*name)[UNITS] || (*name)[UNITS] == '\\') *name = current;
}

// Both views share HKLM\SYSTEM and the list of time zones, with all below.
// The keys are in the 64-bit one.
static int shared_place(const Key *key) {
    static const Unit *const places[] = {
        L"\\KSYSTEM", L"\\KSOFTWARE\\KMICROSOFT\\KWINDOWS~0020NT\\KCURRENTVERSION\\KTIME~0020ZONES"};
    if (key->root != MACHINE || key->temporary) return 0;
    for (unsigned i = 0; i < sizeof places / sizeof *places; ++i) {
        const Unit *name = key->path + ROOT_UNITS + 10, *place = places[i];
        while (*place && wxe_uppercase(*name) == *place) name++, place++;
        if (!*place && (!*name || *name == '\\')) return 1;
    }
    return 0;
}
static int shared_key(Key *key, int create) {
    Unit *view = key->path + ROOT_UNITS + 9;
    if (!shared_place(key) || *view != '3') return 0;
    *view = '6';
    if (!create) return 0;
    // Maybe only programs with 32 bits have been here.
    Unit next = view[1];
    view[1] = 0;
    int err = directory(key->path);
    view[1] = next;
    return err;
}

static int package_key(const Key *key);
static unsigned full_name(const Key *key, Unit *out);

#include "registry_user_views.h"
static int users_rights(const Key *, unsigned *);
static int list_file(const Key *, unsigned, Unit *);
static int open_physical(Handle h, const Unit *name, unsigned access, int create, Handle *out, unsigned *disp) {
    if (!out || ((access & 0x300) == 0x300))
        return INVALID;
    *out = 0;
    Key key;
    int err = lookup(h, &key);
    if (err)
        return err;
    if (!name)
        name = L"";
    if (key.legacy) return DENIED;
    // Windows checks the key itself here, never the rights of the given
    // handle, also when an empty name opens the same key again. Machine
    // writes are checked below.
    if ((create && key.package) || (!*name && (key.package || key.system) && (access & 6)))
        return DENIED;
    if (access & 0x300) {
        // Another view than the parent's names the same place over there.
        if (*key.path && key.view != (access & 0x300) &&
            (err = switch_user_class(&key, access & 0x300, create))) return err;
        if (*key.path && key.view != (access & 0x300) && key.root == MACHINE && !shared_place(&key)) {
            key.path[ROOT_UNITS + 9] = access & VIEW_64 ? '6' : '3';
            if (create && !key.path[ROOT_UNITS + 10] && (err = directory(key.path)))
                return err;
        }
        key.view = access & 0x300;
    }
    key.access = access;
    key.tags = 0;
    // Only the HKCU base path and protected machine writes consume the UID.
    // Always resolve it afresh for those operations.
    unsigned uid = 0;
    int protected_write = key.root != USER && (create || (access & 6));
    if ((protected_write || (key.root == USER && !*key.path)) && !principal(&uid))
        return DENIED;
    // Without administrator rights, the lists of the keys decide.
    int limited = protected_write && !administrator(uid);
    int system = key.root == MACHINE && !key.path[0] ? system_key(name) : 0;
    if (system && (create || (access & 6)))
        return DENIED;
    if (*name)
        key.system = system;
    Unit *path = key.path;
    unsigned n = 0;
    if (!*path) {
        const Unit *root = disk_root;
        while (*root)
            append(path, &n, *root++);
        if (create && (err = directory(path)))
            return err;
        append(path, &n, '\\');
        hex(path, &n, key.root, 8);
        if (key.root == USER) {
            append(path, &n, '-');
            hex(path, &n, uid, 8);
        }
        // HKCU shares a hive, with redirection below Classes. Separate hives
        // represent the two machine views.
        if (key.root == MACHINE)
            append(path, &n, key.view == VIEW_64 ? '6' : '3');
        if (create && (err = directory(path)))
            return err;
    } else
        while (path[n])
            n++;
    unsigned disposition = 2;
    // A key that exists has all keys above it. So the storage is asked once
    // for the whole name at first. Only without an answer, each part is looked
    // for, because every one of them can be volatile or come from a package.
    const Unit *const whole = name;
    const unsigned start = n, view = key.view;
    const Unit shown = path[ROOT_UNITS + 9]; // The view as the path has it
    int at_once = !create && !key.temporary && !key.system && !key.package && !in_app(path);
again:
    while (*name) {
        if (*name == '\\')
            return INVALID;
        if ((err = wow64_node(&key, n, &name, create)) >= 0) {
            if (err)
                return err;
            disposition = 2;
            if (*name)
                name++;
            continue;
        }
        if ((err = user_class_parent(&key, &n, name, create, at_once))) return err;
        unsigned marker = n + 1;
        const Unit *part = name;
        control_set(&key, &part);
        const Unit *spelling = part;
        if (part != name)
            while (*name && *name != '\\') name++;
        if ((err = component(path, &n, part == name ? &name : &part, 0)))
            return err;
        if (*name)
            name++;
        int hardware = hardware_key(&key);
        if (hardware) {
            if (create || (access & 6)) return DENIED;
            if (hardware < 0) return MISSING;
            key.system = hardware;
        } else if (!key.system) {
            if ((err = shared_key(&key, create))) return err;
            if (at_once) {
                if (*name) continue;
                if (is_directory(path)) break;
                if (GetLastError() != MISSING) {
                    // Not even the key above is there.
                    at_once = 0;
                    name = whole;
                    path[n = start] = 0;
                    key.view = view;
                    if (key.root == MACHINE) path[ROOT_UNITS + 9] = shown;
                    goto again;
                }
            }
            if (limited && create && !is_directory(path)) {
                Unit tail[2] = {path[marker - 1], 0};
                unsigned rights = 0;
                if (key.temporary || !tail[0]) return DENIED;
                path[marker - 1] = 0;
                err = users_rights(&key, &rights);
                path[marker - 1] = tail[0];
                if (err) return err;
                if (!(rights & ACCESS_CREATE)) return DENIED;
            }
            err = key_component(&key, marker, spelling, create, &disposition);
            if (err && (err != MISSING || create || !package_key(&key)))
                return err;
            key.package = err == MISSING;
        }
    }
    if (limited && (access & 6)) {
        unsigned rights;
        if ((err = users_rights(&key, &rights))) return err;
        if (access & 6 & ~rights) return DENIED;
    }
    err = publish(&key, out);
    if (!err && disp)
        *disp = disposition;
    return err;
}
static long open_nt(Handle h, const Unit *name, unsigned access, int create, Handle *out, unsigned *disp) {
    if (!out)
        return INVALID;
    *out = 0;
    if (!name)
        name = L"";
    if (*name == '\\')
        return INVALID;
    Unit path[MAX_PATH_UNITS + 64];
    unsigned n = 0, root = root_id(h);
    if (!root && !handle_slot(h))
        return INVALID_HANDLE; // ntdll takes 0 for an absolute name
    if (root) {
        Key hive;
        lookup(h, &hive);
        if (root == USER) {
            unsigned uid;
            if (!principal(&uid))
                return DENIED;
            hive.path[ROOT_UNITS + 9] = '-';
            unsigned at = ROOT_UNITS + 10;
            hex(hive.path, &at, uid, 8);
        } else {
            hive.path[ROOT_UNITS + 9] = root == MACHINE ? hive.view == VIEW_64 ? '6' : '3' : 0;
        }
        n = full_name(&hive, path);
        path[n++] = '\\';
        h = 0;
    }
    const unsigned given = n;
    while (*name) {
        if (n + 1 >= sizeof path / sizeof *path)
            return TOO_LONG;
        path[n++] = *name++;
    }
    path[n] = 0;
    NtKeyString text = {(uint16_t)(2 * n), (uint16_t)(2 * n + 2), path};
    NtKeyAttributes a = {.length = sizeof a, .root = h, .name = &text, .flags = 0x40};
    if (!create)
        return key_error(NtOpenKeyEx(out, access, &a, 0));
    unsigned status = NtCreateKey(out, access, &a, 0, NULL, create == VOLATILE, disp);
    // NtCreateKey need not make the keys above the last one. A package that
    // puts its own function in its place relies on getting them one by one.
    if (status != 0xc0000034u && status != 0xc000003au)
        return key_error(status);
    for (unsigned i = given + 1; i < n; ++i) {
        if (path[i] != '\\')
            continue;
        Handle above;
        text.length = (uint16_t)(2 * i);
        status = NtCreateKey(&above, 0x20019, &a, 0, NULL, create == VOLATILE, NULL);
        if (status)
            return key_error(status);
        NtClose(above);
    }
    text.length = (uint16_t)(2 * n);
    return key_error(NtCreateKey(out, access, &a, 0, NULL, create == VOLATILE, disp));
}
// RegOverridePredefKey puts another key in the place of a hive for this
// process, so that a program can watch what a component registers.
static Handle overrides[16];
static Handle redirected(Handle h) {
    unsigned root = root_id(h);
    Handle other = root ? __atomic_load_n(&overrides[root & 15], __ATOMIC_ACQUIRE) : 0;
    return other ? other : h;
}
// The name of a key that was opened below HKCR, without the hive it is in.
// Returns its length, or 0 for other keys.
static unsigned classes_name(Handle h, Unit out[MAX_PATH_UNITS + 64], unsigned *view) {
    Key key;
    if (root_id(h) || lookup(h, &key) || !key.classes) return 0;
    const Unit *name = out;
    full_name(&key, out);
    // \REGISTRY\USER\(user)\SOFTWARE\CLASSES, \REGISTRY\MACHINE\SOFTWARE\CLASSES
    // or \REGISTRY\WXE\80000000. The 32-bit classes of the machine have a node more.
    int narrow = key.root == MACHINE && key.path[ROOT_UNITS + 9] == '3';
    for (unsigned i = key.root == USER || narrow ? 6 : key.root == MACHINE ? 5 : 4; i; ++name) {
        if (!*name) return 0;
        if (*name == '\\') --i;
    }
    // Retrying HKCR in another view needs the logical name. Keep an
    // explicitly requested Wow6432Node, strip only an implicit one.
    if (key.redirected_class) name += sizeof L"Wow6432Node" / sizeof(Unit);
    unsigned n = 0;
    while (name[n]) ++n;
    for (unsigned i = 0; i <= n; ++i) out[i] = name[i];
    *view = key.view;
    return n;
}
static int missing_key(int err) { return err == MISSING || err == PATH_NOT_FOUND; }
static int from_classes(int err, const Handle *out) {
    KeySlot *slot = err ? NULL : handle_slot(*out);
    if (slot) slot->key.classes = 1; // Nobody else knows the handle yet.
    return err;
}
// A key that only a package brings along cannot be written. Those who want to
// write give `package`: the key is put aside there and a stored one looked for.
static int open_stored(Handle h, const Unit *name, unsigned access, Handle *out, Handle *package) {
    int err = open_nt(h, name, access, 0, out, NULL);
    KeySlot *slot = err ? NULL : handle_slot(*out);
    if (!package || !slot || !slot->key.package) return err;
    if (*package) RegCloseKey(*out);
    else *package = *out;
    *out = 0;
    return MISSING;
}
// Without a stored key the package's one is opened, creating makes a real one.
static int or_package(int err, int create, Handle *out, Handle package) {
    if (!package) return err;
    if (create || !missing_key(err)) RegCloseKey(package);
    else *out = package, err = 0;
    return err;
}
static int open_classes(const Unit *name, unsigned access, Handle *out, Handle *package) {
    static const Unit classes[] = L"Software\\Classes\\";
    Unit path[MAX_PATH_UNITS];
    unsigned n = sizeof classes / sizeof(Unit) - 1;
    copy(path, classes, sizeof classes);
    for (unsigned i = 0; name[i]; ++i) {
        if (n + 1 >= MAX_PATH_UNITS)
            return open_stored(0x80000000u, name, access, out, package);
        path[n++] = name[i];
    }
    path[n] = 0;
    int err = open_stored(USER, path, access, out, package);
    if (missing_key(err))
        err = open_stored(0x80000000u, name, access, out, package);
    if (missing_key(err))
        err = open_stored(MACHINE, path, access, out, package);
    return err;
}
// A name below HKCR stands for the classes of the user, then for those of the
// machine, whatever the access. Creating a key opens the one that is there.
// Return a handle in the actual backing hive to preserve relative opens,
// account isolation and WOW64 view. New keys stay in the hive of HKCR. The
// handle remembers where it comes from: its subkeys can be in another hive.
static int open_key(Handle h, const Unit *name, unsigned access, int create, Handle *out, unsigned *disp) {
    h = redirected(h);
    if (!name || !*name)
        return open_nt(h, name, access, create, out, disp);
    Unit path[MAX_PATH_UNITS + 64];
    unsigned n, view;
    // Set value, create key, all that is allowed, or a generic right to write
    Handle package = 0, *aside = create || (access & 0x52000006u) ? &package : NULL;
    if ((n = classes_name(h, path, &view))) {
        int err = open_stored(h, name, access, out, aside);
        if (missing_key(err)) {
            path[n++] = '\\';
            for (unsigned i = 0; n < MAX_PATH_UNITS && (path[n] = name[i]); ++i) ++n;
            if (n < MAX_PATH_UNITS)
                err = open_classes(path, access & (VIEW_64 | VIEW_32) ? access : access | view, out, aside);
        }
        err = or_package(err, create, out, package);
        if (create && missing_key(err)) {
            const KeySlot *slot = handle_slot(h);
            int brought = slot && slot->key.package && n < MAX_PATH_UNITS;
            return from_classes(open_nt(brought ? 0x80000000u : h, brought ? path : name, access, create, out, disp), out);
        }
        if (create && !err && disp)
            *disp = 2; // REG_OPENED_EXISTING_KEY
        return from_classes(err, out);
    }
    if (root_id(h) != 0x80000000u)
        return open_nt(h, name, access, create, out, disp);
    int err = open_classes(name, access, out, aside);
    err = or_package(err, create, out, package);
    if (create && missing_key(err))
        return from_classes(open_nt(h, name, access, create, out, disp), out);
    if (create && !err && disp)
        *disp = 2; // REG_OPENED_EXISTING_KEY
    return from_classes(err, out);
}

long API(RegOpenKeyExW, 20)
    RegOpenKeyExW(Handle key, const Unit *name, unsigned options, unsigned access, Handle *out) {
    if (options & ~12u) // without links and backup rights, these two change nothing
        return UNSUPPORTED;
    return open_key(key, name, access, 0, out, NULL);
}
long API(RegOpenKeyW, 12) RegOpenKeyW(Handle key, const Unit *name, Handle *out) {
    return open_key(key, name, 0x20019, 0, out, NULL);
}
long API(RegOverridePredefKey, 8) RegOverridePredefKey(Handle hive, Handle key) {
    unsigned root = root_id(hive);
    if (!root) return INVALID_HANDLE;
    Handle own = 0;
    if (key) { // The caller may close its handle.
        Key source;
        int err = root_id(key) ? INVALID_HANDLE : lookup(key, &source);
        if (err || (err = publish(&source, &own))) return err;
    }
    own = __atomic_exchange_n(&overrides[root & 15], own, __ATOMIC_ACQ_REL);
    return own ? RegCloseKey(own) : 0;
}
long API(RegCreateKeyExW, 36)
    RegCreateKeyExW(Handle key, const Unit *name, unsigned reserved, Unit *cls, unsigned options,
                    unsigned access, void *security, Handle *out, unsigned *disp) {
    if (reserved)
        return INVALID;
    // Without a descriptor the attributes only ask for a handle to inherit.
    // .NET always passes them, with every field zero.
    if (options > 1 || (security && ((void **)security)[1]) || (cls && *cls))
        return UNSUPPORTED;
    return open_key(key, name, access, options ? VOLATILE : 1, out, disp);
}

static int value_path(Key *key, const Unit *name, unsigned need) {
    if (!(key->access & need))
        return DENIED;
    if (!key->path[0])
        return need == ACCESS_QUERY ? MISSING : UNSUPPORTED;
    if ((key->system || key->package) && need != ACCESS_QUERY)
        return DENIED;
    if (!name)
        name = L"";
    unsigned n = 0;
    while (key->path[n])
        n++;
    return component(key->path, &n, &name, 1);
}
static int resolve(Handle h, Key *key, unsigned need) {
    if (!root_id(h))
        return lookup(h, key);
    Handle opened;
    int err = open_key(h, NULL, need, 0, &opened, NULL);
    if (err)
        return err;
    err = lookup(opened, key);
    RegCloseKey(opened);
    return err;
}

#include "registry_notify.h"

typedef struct {
    unsigned subkeys, longest_key, values, longest_value, largest_size;
    unsigned written[2]; // when the youngest value was written
    int (*visit)(void *, const Unit *, unsigned);
    void *context;
} Inventory;

typedef struct {
    unsigned index, units;
    int directory, found, shadow;
    unsigned written[2];
    Unit name[260];
} Selection;

// Keep the later one of two file times.
static void later(unsigned time[2], const unsigned other[2]) {
    if (other[1] > time[1] || (other[1] == time[1] && other[0] > time[0])) copy(time, other, 8);
}

static void add_value(Inventory *inv, unsigned units, unsigned bytes) {
    ++inv->values;
    if (units > inv->longest_value)
        inv->longest_value = units;
    if (bytes > inv->largest_size)
        inv->largest_size = bytes;
}

#include "appv_registry.h"

static int hardware_inventory(int system, Inventory *inv, Selection *pick) {
    for (int directory = 0; directory < 2; ++directory) {
        Unit digits[11];
        const Unit *name;
        for (unsigned i = 0; (name = hardware_entry(system, directory, i, digits)); ++i) {
            unsigned n = 0, bytes = 0;
            if (!directory && system_value(system, name, NULL, NULL, &bytes)) continue;
            while (name[n]) ++n;
            if (pick && pick->directory == directory && pick->index == (directory ? inv->subkeys : inv->values)) {
                copy(pick->name, name, (n + 1) * 2);
                pick->units = n;
                pick->found = 1;
                return 0;
            }
            if (!directory) add_value(inv, n, bytes);
            else {
                ++inv->subkeys;
                if (n > inv->longest_key) inv->longest_key = n;
            }
        }
    }
    return 0;
}
static int system_inventory(int system, Inventory *inv, Selection *pick) {
    if (system >= HARDWARE) return hardware_inventory(system, inv, pick);
    const Unit *const *names = system_keys[system - 1].names;
    for (unsigned i = 0; i < 4; ++i) {
        unsigned n = 0, bytes = 0;
        int err = system_value(system, names[i], NULL, NULL, &bytes);
        if (err)
            return err;
        while (names[i][n])
            ++n;
        if (pick && !pick->directory && pick->index == i) {
            copy(pick->name, names[i], (n + 1) * 2);
            pick->units = n;
            pick->found = 1;
        }
        add_value(inv, n, bytes);
    }
    return 0;
}

// Decode the length in UTF-16 code units. Escaped punctuation and each
// surrogate occupy five filesystem characters but one registry unit.
static int add_entry(Inventory *inv, const FindData *entry, Selection *pick, int shadow) {
    int directory = (entry->attributes & 16) != 0;
    const Unit *s = entry->name;
    if (shadow && !directory)
        return 0;
    if (*s++ != (directory ? (shadow ? 'T' : 'K') : 'V'))
        return 0;
    int selected = pick && pick->directory == directory &&
                   (inv->visit || pick->index == (directory ? inv->subkeys : inv->values));
    unsigned units = 0;
    while (*s) {
        Unit c = *s++;
        if (c == '~' || c == '!') {
            unsigned digits = c == '~' ? 4 : 2;
            c = 0;
            for (unsigned i = 0; i < digits; ++i) {
                Unit digit = *s++;
                if (digit >= 'A' && digit <= 'F')
                    digit = digit - 'A' + 10;
                else if (digit >= '0' && digit <= '9')
                    digit -= '0';
                else
                    return CORRUPT;
                c = (c << 4) | digit;
            }
            if (!c || (directory && c == '\\'))
                return CORRUPT;
        } else if (!plain(c) && !(c >= 'a' && c <= 'z'))
            return CORRUPT;
        if (selected)
            pick->name[units] = c;
        ++units;
    }
    if (selected) {
        pick->name[units] = 0;
        pick->units = units;
        pick->shadow = shadow;
        pick->written[0] = entry->written[0];
        pick->written[1] = entry->written[1];
        if (inv->visit)
            return units || !directory ? inv->visit(inv->context, pick->name, units) : CORRUPT;
        pick->found = 1;
    }
    if (directory) {
        if (!units)
            return CORRUPT;
        ++inv->subkeys;
        if (units > inv->longest_key)
            inv->longest_key = units;
    } else {
        // Every stored value starts with a DWORD containing its type.
        if (entry->high || entry->low < 4 || entry->low > LIMIT + 4)
            return CORRUPT;
        add_value(inv, units, entry->low - 4);
        later(inv->written, entry->written);
    }
    return 0;
}

// Start a pass over the stored or the volatile half of a key. *search stays
// invalid without an error if there is nothing to list.
static int begin_scan(const Key *key, int shadow, int kinds, FindData *data, Handle *search) {
    *search = (Handle)-1;
    Unit pattern[MAX_PATH_UNITS];
    unsigned n = 0;
    while (key->path[n]) {
        pattern[n] = key->path[n];
        ++n;
    }
    pattern[n] = 0;
    if (shadow) {
        copy(pattern, ram_root, ROOT_UNITS * sizeof(Unit));
        if (!is_directory(pattern))
            return 0;
    }
    *search = key_find_first(pattern, data, kinds);
    if (*search == (Handle)-1) {
        unsigned err = GetLastError();
        // A predefined hive exists before the first write materializes
        // its backing directory. Do not mask a disappeared descendant
        // or a malformed hive stored as a regular file.
        if (err == PATH_NOT_FOUND && !shadow) {
            unsigned i = ROOT_UNITS + 1;
            while (key->path[i] && key->path[i] != '\\')
                ++i;
            if (!key->path[i] && key_attributes(key->path) == ~0u) {
                unsigned missing = GetLastError();
                if (missing == MISSING || missing == PATH_NOT_FOUND)
                    return 0;
            }
        }
        // Empty directories may have no matches.
        return err == MISSING ? 0 : (err ? (int)err : DENIED);
    }
    return 0;
}

static int scan(const Key *key, Inventory *inv, Selection *pick, int shadow) {
    FindData data;
    Handle search;
    // Others count what they pass, see remove_contents().
    int kinds = !inv->visit ? LIST_KEYS | LIST_VALUES : pick->directory ? LIST_KEYS : LIST_VALUES;
    int err = begin_scan(key, shadow, kinds, &data, &search);
    if (err || search == (Handle)-1)
        return err;
    for (;;) {
        err = add_entry(inv, &data, pick, shadow);
        if (err || (pick && pick->found))
            break;
        if (!key_find_next(search, &data)) {
            unsigned last = GetLastError();
            if (last != 18) // ERROR_NO_MORE_FILES
                err = last ? (int)last : DENIED;
            break;
        }
    }
    if (!key_find_close(search) && !err)
        return INVALID_HANDLE;
    return err;
}

static int inventory(const Key *key, Inventory *inv, Selection *pick) {
    if (key->package)
        return package_inventory(key, inv, pick);
    if (key->system)
        return system_inventory(key->system, inv, pick);
    int err = scan(key, inv, pick, 0);
    if (err || key->temporary || (pick && (pick->found || !pick->directory)))
        return err;
    return scan(key, inv, pick, 1);
}

// Internal inventory consumers can enumerate a user key in one pass. Each
// RegEnumKeyExW(index) otherwise starts a new scan of the same directory.
int wxe_user_subkeys(const Unit *path, int (*visit)(void *, const Unit *, unsigned), void *context) {
    Handle h;
    int err = open_key(USER, path, ACCESS_ENUMERATE, 0, &h, NULL);
    if (err)
        return err;
    Key key;
    err = resolve(h, &key, ACCESS_ENUMERATE);
    RegCloseKey(h);
    if (err)
        return err;
    Inventory inv = {.visit = visit, .context = context};
    Selection pick;
    pick.directory = 1;
    pick.found = 0;
    pick.index = 0;
    return inventory(&key, &inv, &pick);
}

// Defined with the other wrappers of ntdll in win32/registry_api.h.
long DECLARE RegQueryInfoKeyW(Handle, Unit *, unsigned *, unsigned *, unsigned *, unsigned *, unsigned *, unsigned *,
                                unsigned *, unsigned *, unsigned *, unsigned *);
long DECLARE RegQueryValueExW(Handle, const Unit *, unsigned *, unsigned *, void *, unsigned *);
long DECLARE RegGetValueW(Handle, const Unit *, const Unit *, unsigned, unsigned *, void *, unsigned *);
long DECLARE RegSetValueExW(Handle, const Unit *, unsigned, unsigned, const void *, unsigned);
long DECLARE RegDeleteValueW(Handle, const Unit *);
long DECLARE RegEnumValueW(Handle, unsigned, Unit *, unsigned *, unsigned *, unsigned *, void *, unsigned *);
long DECLARE RegEnumKeyExW(Handle, unsigned, Unit *, unsigned *, unsigned *, Unit *, unsigned *, unsigned *);

long API(RegQueryInfoKeyA, 48)
    RegQueryInfoKeyA(Handle h, char *cls, unsigned *class_units, unsigned *reserved,
                     unsigned *subkeys, unsigned *max_key, unsigned *max_class, unsigned *values,
                     unsigned *max_name, unsigned *max_size, unsigned *security, unsigned *last_write) {
    // The WXE registry accepts only empty class names. Use a temporary
    // UTF-16 terminator so the ANSI caller only needs a single byte.
    Unit empty;
    long err = RegQueryInfoKeyW(h, cls ? &empty : NULL, class_units, reserved, subkeys, max_key,
                                max_class, values, max_name, max_size, security, last_write);
    if (!err && cls)
        *cls = 0;
    return err;
}

static int value_filter(unsigned kind, unsigned flags) {
    unsigned mask = kind <= 4 ? 1u << kind : kind == 7 ? 32 : kind == 11 ? 64 : 0;
    if ((flags & 0xffff) && !(flags & mask))
        return 1630;
    return 0;
}

// Use the caller's WXE process environment and return byte lengths, while
// ExpandEnvironmentStringsW measures UTF-16 units including the terminator.
static int expand_string(const Unit *text, unsigned count, void *data, unsigned *bytes) {
    if (count > 4096) // MAX_WXE_STRING in the native API
        return TOO_LONG;
    unsigned cap = data ? *bytes / sizeof(Unit) : 0;
    unsigned units = ExpandEnvironmentStringsW(text, data, cap);
    if (!units)
        return CORRUPT;
    if (units > LIMIT / sizeof(Unit))
        return TOO_LONG;
    if (bytes)
        *bytes = units * sizeof(Unit);
    return data && units > cap ? MORE : 0;
}

// RegGetValue repairs absent terminators without changing the stored bytes
// returned by RegQueryValueEx. Counted REG_MULTI_SZ may contain embedded NULs.
// text has room for two more units.
static int get_string(Unit *text, unsigned kind, unsigned size, int expand, void *data, unsigned *bytes) {
    if (size & 1)
        return CORRUPT;
    unsigned count = size / sizeof(Unit);
    if (!count || text[count - 1])
        text[count++] = 0;
    if (kind == 7 && (count < 2 || text[count - 2]))
        text[count++] = 0;
    if (expand)
        return expand_string(text, count, data, bytes);
    if (!bytes)
        return 0;
    unsigned needed = count * sizeof(Unit), cap = *bytes;
    *bytes = needed;
    if (data && cap < needed)
        return MORE;
    if (data)
        copy(data, text, needed);
    return 0;
}

// No path to a value of an open key: somebody has deleted the key since.
static int value_error(void) {
    int err = (int)GetLastError();
    return err == 3 ? 1018 : err ? err : DENIED; // ERROR_KEY_DELETED
}

// Type, size and data come with one access each time, so they belong together.
static int query_stored(const Unit *path, unsigned *type, void *data, unsigned *bytes) {
    struct { unsigned kind; uint8_t data[508]; } head;
    unsigned size, cap = data ? *bytes : 0, room = sizeof head;
    uint8_t *whole = NULL, *record = (uint8_t *)&head;
    for (;;) {
        if (!key_get(path, 0, record, room, &size)) {
            int err = value_error();
            if (whole) HeapFree(GetProcessHeap(), 0, whole);
            return err;
        }
        // A long value that somebody wants is read again as a whole.
        if (size <= room || size > LIMIT + 4 || !data || size - 4 > cap) break;
        if (whole) HeapFree(GetProcessHeap(), 0, whole);
        if (!(whole = record = HeapAlloc(GetProcessHeap(), 0, room = size))) return 8;
    }
    int err = size < 4 || size > LIMIT + 4 ? CORRUPT : 0;
    if (!err) {
        if (type) copy(type, record, 4);
        if (bytes) *bytes = size - 4;
        if (data && cap < size - 4) err = MORE;
        else if (data) copy(data, record + 4, size - 4);
    }
    if (whole) HeapFree(GetProcessHeap(), 0, whole);
    return err;
}

static int query_physical(const Key *from, const Unit *name, unsigned *type, void *data, unsigned *bytes) {
    Key key;
    int err = 0;
    copy(&key, from, sizeof key);
    if (key.package) {
        if (!(key.access & ACCESS_QUERY))
            return DENIED;
        unsigned class_bytes;
        const Unit *class_value = class_default(&key, &class_bytes);
        if (class_value) {
            if (name && *name) return MISSING;
            unsigned cap = data ? *bytes : 0;
            if (type) *type = 1;
            if (bytes) *bytes = class_bytes;
            if (data && cap < class_bytes) return MORE;
            if (data) copy(data, class_value, class_bytes);
            return 0;
        }
        for (unsigned i = 0; i < language_count; ++i) {
            const PackageValue *v = language_values + i;
            if (!name || !equal(v->name, name) || !equal(v->path, key.path + ROOT_UNITS + 10))
                continue;
            unsigned cap = data ? *bytes : 0;
            if (type)
                *type = 4;
            if (bytes)
                *bytes = 4;
            if (data && cap < 4)
                return MORE;
            if (data)
                copy(data, &v->value, 4);
            return 0;
        }
        return MISSING;
    }
    if ((err = value_path(&key, name, ACCESS_QUERY)))
        return err;
    if (key.system)
        return system_value(key.system, name ? name : L"", type, data, bytes);
    if (stored(key.path)) return query_stored(key.path, type, data, bytes);
    Handle file = CreateFileW(key.path, 0x80000000u, 7, NULL, 3, 0, 0);
    if (file == (Handle)-1)
        return (long)GetLastError();
    // Most values are short: one read brings the type, the data and the end.
    struct { unsigned kind; uint8_t data[508]; } head;
    uint64_t len = 0;
    unsigned got = 0;
    int read = ReadFile(file, &head, sizeof head, &got, NULL);
    if (read) len = got;
    if (!read || (got == sizeof head && !GetFileSizeEx(file, &len)) || got < 4 || len < got || len > LIMIT + 4)
        err = CORRUPT;
    else {
        unsigned n = (unsigned)len - 4, cap = data ? *bytes : 0, near = got - 4, rest = n - near;
        if (type)
            *type = head.kind;
        if (bytes)
            *bytes = n;
        if (data && cap < n)
            err = MORE;
        else if (data) {
            copy(data, head.data, near);
            if (rest && (!ReadFile(file, (uint8_t *)data + near, rest, &got, NULL) || got != rest))
                err = CORRUPT;
        }
    }
    CloseHandle(file);
    return err;
}

#include "registry_legacy_classes.h"

// Programs list a key with index 0, 1, 2, ... Keep the directory search of
// recent enumerations, or a key with n entries costs n passes over it.
typedef struct {
    Handle key, search;
    unsigned next, used, units; // units and name: the entry before next
    int directory, shadow;
    unsigned written[2];
    Unit path[MAX_PATH_UNITS], name[260];
} Cursor;
static Cursor cursors[16];
static unsigned cursor_lock, cursor_clock;
static void lock_cursors(void) {
    while (__atomic_exchange_n(&cursor_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock_cursors(void) {
    __atomic_store_n(&cursor_lock, 0, __ATOMIC_RELEASE);
}

// By handle, or by a changed child of the listed key, or with a whole tree.
// The storage root of the two paths may differ.
static void close_cursors(Handle h, const Unit *path, int tree) {
    if (!__atomic_load_n(&cursor_clock, __ATOMIC_ACQUIRE)) return;
    lock_cursors();
    for (unsigned i = 0; i < 16; ++i) {
        Cursor *c = cursors + i;
        if (!c->key) continue;
        int match = h && c->key == h;
        if (path) {
            unsigned n = ROOT_UNITS;
            while (path[n] && path[n] == c->path[n]) ++n;
            if (!path[n]) match = tree ? !c->path[n] || c->path[n] == '\\' : !c->path[n];
            else if (!c->path[n] && path[n] == '\\' && c->directory == (path[n + 1] != 'V')) {
                while (path[++n] && path[n] != '\\') {}
                match = !path[n];
            }
        }
        if (!match) continue;
        if (c->search != (Handle)-1) key_find_close(c->search);
        c->key = 0;
    }
    unlock_cursors();
}

static int advance(Cursor *c, const Key *key, Selection *pick) {
    FindData data;
    for (;;) {
        int err = 0, more = 1;
        if (c->search == (Handle)-1) {
            err = begin_scan(key, c->shadow, c->directory ? LIST_KEYS : LIST_VALUES, &data, &c->search);
            more = c->search != (Handle)-1;
        } else if (!key_find_next(c->search, &data)) {
            unsigned last = GetLastError();
            if (last != 18) err = last ? (int)last : DENIED;
            more = 0;
        }
        if (err) return err;
        if (more) {
            Inventory inv = {0};
            pick->index = 0;
            pick->found = 0;
            if ((err = add_entry(&inv, &data, pick, c->shadow))) return err;
            if (!pick->found) continue;
            ++c->next;
            return 0;
        }
        if (c->search != (Handle)-1) key_find_close(c->search);
        c->search = (Handle)-1;
        pick->found = 0;
        if (c->shadow || !c->directory || key->temporary) return 0;
        c->shadow = 1;
    }
}

static int select_entry(Handle h, const Key *key, Selection *pick) {
    const unsigned index = pick->index;
    Cursor *slot = NULL, *oldest = NULL;
    lock_cursors();
    for (unsigned i = 0; i < 16; ++i) {
        Cursor *c = cursors + i;
        if (c->key == h && c->directory == pick->directory && equal(c->path, key->path)) slot = c;
        if (!oldest || (oldest->key && (!c->key || cursor_clock - c->used > cursor_clock - oldest->used))) oldest = c;
    }
    // Asking again, with a larger buffer or for the data, repeats an entry.
    // Index 0 always starts over and sees what other processes changed.
    if (slot && index && index + 1 == slot->next) {
        copy(pick->name, slot->name, 2 * (slot->units + 1));
        pick->units = slot->units;
        pick->shadow = slot->shadow;
        copy(pick->written, slot->written, sizeof pick->written);
        pick->found = 1;
        unlock_cursors();
        return 0;
    }
    if (!slot) slot = oldest;
    else if (index && index >= slot->next) goto ready;
    if (slot->key && slot->search != (Handle)-1) key_find_close(slot->search);
    slot->key = h;
    slot->search = (Handle)-1;
    slot->next = 0;
    slot->directory = pick->directory;
    slot->shadow = 0;
    copy(slot->path, key->path, sizeof slot->path);
ready:
    slot->used = ++cursor_clock;
    int err;
    do err = advance(slot, key, pick);
    while (!err && pick->found && slot->next <= index);
    if (err || !pick->found) slot->key = 0;
    else {
        slot->units = pick->units;
        copy(slot->written, pick->written, sizeof slot->written);
        copy(slot->name, pick->name, 2 * (pick->units + 1));
    }
    if (!slot->key && slot->search != (Handle)-1) key_find_close(slot->search);
    unlock_cursors();
    pick->index = index;
    return err;
}

static int select_name(Handle h, Selection *pick, Key *key) {
    unsigned need = pick->directory ? ACCESS_ENUMERATE : ACCESS_QUERY;
    int err = lookup(h, key);
    if (err)
        return err;
    if (!(key->access & need))
        return DENIED;
    Inventory inv = {0};
    pick->found = pick->shadow = 0;
    pick->written[0] = pick->written[1] = 0;
    if (key->package || key->system)
        err = inventory(key, &inv, pick);
    else
        err = select_entry(h, key, pick);
    return err ? err : pick->found ? 0 : 259; // ERROR_NO_MORE_ITEMS
}

// Create a file for a value of a volatile key that belongs to this call alone.
// These hives lie apart from each other in memory, so it starts in its own.
static int staging_file(const Key *key, Unit *temp, Handle *file) {
    Unit folder[ROOT_UNITS + 24];
    unsigned n = 0;
    for (; n < ROOT_UNITS + 23 && key->path[n] && (n <= ROOT_UNITS || key->path[n] != '\\'); ++n)
        folder[n] = key->path[n];
    folder[n] = 0;
    // A nonzero unique value asks only for the path. Create the file
    // exclusively and keep this handle until the full value is written.
    // Never open, truncate or delete a name that belonged to another writer.
    static unsigned sequence;
    unsigned salt = GetCurrentProcessId() * 40503u;
    for (unsigned attempt = 0; attempt < 256; ++attempt) {
        unsigned id = (salt + __atomic_add_fetch(&sequence, 1, __ATOMIC_RELAXED)) & 0xffff;
        if (!id) continue;
        if (!GetTempFileNameW(folder, L"REG", id, temp))
            return (int)GetLastError();
        *file = CreateFileW(temp, 0x40000000u, 0, NULL, 1, 0, 0);
        if (*file != (Handle)-1) return 0;
        unsigned reason = GetLastError();
        if (reason != 80 && reason != 183 && reason != 32)
            return reason ? (int)reason : DENIED;
    }
    return 80;
}

#include "registry_security.h"

// Changes reach the disk within about a second, as the lazy writer of
// Windows does it. This call returns only after all of them are there.
static int app_save(const Unit *path);
static int flush_key(const Key *key) {
    if (in_app(key->path)) return app_save(key->path);
    return key->temporary || store_flush(key->path) ? 0 : (int)GetLastError();
}

static int set_key(const Key *to, const Unit *name, unsigned kind, const void *data, unsigned n) {
    if (n > LIMIT || (n && !data))
        return INVALID;
    Key key;
    copy(&key, to, sizeof key);
    int err = value_path(&key, name, ACCESS_SET);
    if (err)
        return err;
    unsigned marker = 0;
    while (to->path[marker]) ++marker;
    ++marker; // the V behind the separator
    if (stored(key.path)) {
        spell(key.path + marker + 1, name ? name : L"");
        int put = key_put(key.path, &kind, 4, data, n, 0);
        unspell(key.path + marker + 1);
        if (!put) return value_error();
        changed(key.path, 4);
        return 0;
    }
    Unit temp[260];
    Handle file;
    if ((err = staging_file(&key, temp, &file))) return err;
    // Keep the type and small payload in a single write. Larger values
    // stream from the caller without allocating an additional copy.
    unsigned char record[512];
    unsigned wrote = 0;
    copy(record, &kind, 4);
    if (n <= sizeof record - 4) {
        if (n) copy(record + 4, data, n);
        if (!WriteFile(file, record, 4 + n, &wrote, NULL) || wrote != 4 + n)
            err = 29;
    } else if (!WriteFile(file, record, 4, &wrote, NULL) || wrote != 4 ||
               !WriteFile(file, data, n, &wrote, NULL) || wrote != n) {
        err = 29;
    }
    if (!CloseHandle(file)) err = 29;
    if (!err && !MoveFileExW(temp, key.path, 1)) {
        unsigned reason = GetLastError();
        err = reason ? (int)reason : DENIED;
    }
    if (err)
        DeleteFileW(temp);
    else
        changed(key.path, 4);
    return err;
}
// Use only names from the registry inventory. Traversal stays in
// one bounded key buffer. A temporary child can sit under a disk parent.
static int remove_contents(Key *key, int tree, int keep, int can_set) {
    unsigned n = 0;
    while (key->path[n])
        ++n;
    const unsigned start = n;
    for (;;) {
        Selection pick;
        Inventory inv = {0};
        pick.index = 0;
        pick.directory = 1;
        pick.found = 0;
        int err = inventory(key, &inv, &pick);
        if (err)
            return err;
        if (pick.found) {
            if (!tree)
                return DENIED;
            unsigned marker = n + 1;
            const Unit *entry = pick.name;
            if ((err = component(key->path, &n, &entry, 0)))
                return err;
            if (pick.shadow) {
                copy(key->path, ram_root, ROOT_UNITS * sizeof(Unit));
                key->path[marker] = 'T';
                key->temporary = 1;
            }
            continue;
        }
        if (inv.values) {
            if (!can_set)
                return DENIED;
            pick.directory = 0;
            Inventory values = {0};
            if ((err = inventory(key, &values, &pick)))
                return err;
            if (!pick.found)
                return MISSING;
            if ((err = value_path(key, pick.name, ACCESS_SET)))
                return err;
            if (!key_unlink(key->path))
                return GetLastError() ? (long)GetLastError() : DENIED;
            changed(key->path, 4);
            key->path[n] = 0;
            continue;
        }
        if (n == start && keep)
            return 0;
        Unit list[MAX_PATH_UNITS];
        if (!list_file(key, n, list)) key_unlink(list);
        if (!key_rmdir(key->path)) {
            unsigned error = GetLastError();
            return error == 3 ? MISSING : error ? (int)error : DENIED;
        }
        changed(key->path, 1);
        if (n == start)
            return 0;
        while (n > start && key->path[n] != '\\')
            --n;
        if (key->path[n + 1] == 'T') {
            copy(key->path, disk_root, ROOT_UNITS * sizeof(Unit));
            key->temporary = 0;
        }
        key->path[n] = 0;
    }
}

static long delete_subkey(Handle h, const Unit *name, unsigned view, int tree) {
    if ((!tree && !name) || (name && !*name))
        return INVALID;
    Key parent;
    h = redirected(h);
    int err = lookup(h, &parent);
    if (err)
        return err;
    int keep = !name;
    if (parent.package || parent.system || (keep && root_id(h)))
        return DENIED;
    // The rights of the parent handle do not matter for a single key. The key
    // itself is opened for deletion below.
    unsigned required = tree ? (0x10000 | ACCESS_QUERY | ACCESS_ENUMERATE) : 0;
    if ((parent.access & required) != required)
        return DENIED;
    unsigned uid;
    if (!principal(&uid) || (parent.root != USER && !administrator(uid)))
        return DENIED;
    if (!keep) {
        Handle sub;
        err = open_key(h, name, view | 0x10000, 0, &sub, NULL); // DELETE
        if (err)
            return err;
        Key target;
        if (!tree) {
            err = key_error(NtDeleteKey(sub));
            RegCloseKey(sub);
            return err;
        }
        err = lookup(sub, &target);
        RegCloseKey(sub);
        if (err || target.system || target.package)
            return err ? err : DENIED;
        copy(&parent, &target, sizeof parent);
    }
    int can_set = !tree || !keep || (parent.access & ACCESS_SET);
    parent.access |= ACCESS_SET;
    return remove_contents(&parent, tree, keep, can_set);
}

long API(RegDeleteKeyW, 8) RegDeleteKeyW(Handle h, const Unit *name) {
    return delete_subkey(h, name, 0, 0);
}
long API(RegDeleteKeyExW, 16) RegDeleteKeyExW(Handle h, const Unit *name, unsigned view, unsigned reserved) {
    // A full access mask is allowed here. Only its view matters.
    view &= VIEW_32 | VIEW_64;
    if (reserved || view == (VIEW_32 | VIEW_64))
        return INVALID;
    return delete_subkey(h, name, view, 0);
}
long API(RegDeleteTreeW, 8) RegDeleteTreeW(Handle h, const Unit *name) {
    return delete_subkey(h, name, 0, 1);
}

static int delete_value(const Key *from, const Unit *name) {
    Key key;
    copy(&key, from, sizeof key);
    int err = value_path(&key, name, ACCESS_SET);
    if (err)
        return err;
    if (!key_unlink(key.path)) return value_error();
    changed(key.path, 4);
    return 0;
}

// ANSI callers share the exact same registry. Convert counted string data
// (including embedded terminators in REG_MULTI_SZ), never DWORDs or blobs.
OS int MultiByteToWideChar(unsigned, unsigned, const char *, int, Unit *, int);
OS int WideCharToMultiByte(unsigned, unsigned, const Unit *, int, char *, int, const char *, int *);
OS Handle GetProcessHeap(void);
OS void *HeapAlloc(Handle, unsigned, size_t);
OS int HeapFree(Handle, unsigned, void *);

static int from_ansi(const char *text, Unit *out) {
    return !text || MultiByteToWideChar(0, 0, text, -1, out, MAX_PATH_UNITS);
}

long API(RegDeleteKeyA, 8) RegDeleteKeyA(Handle key, const char *name) {
    Unit path[MAX_PATH_UNITS];
    return from_ansi(name, path) ? RegDeleteKeyW(key, name ? path : NULL) : TOO_LONG;
}

long API(RegDeleteKeyExA, 16) RegDeleteKeyExA(Handle key, const char *name, unsigned view, unsigned reserved) {
    Unit path[MAX_PATH_UNITS];
    return from_ansi(name, path) ? RegDeleteKeyExW(key, name ? path : NULL, view, reserved) : TOO_LONG;
}
long API(RegDeleteTreeA, 8) RegDeleteTreeA(Handle key, const char *name) {
    Unit path[MAX_PATH_UNITS];
    return from_ansi(name, path) ? RegDeleteTreeW(key, name ? path : NULL) : TOO_LONG;
}

long API(RegSetValueExA, 24)
    RegSetValueExA(Handle key, const char *name, unsigned reserved, unsigned kind,
                   const void *data, unsigned bytes) {
    Unit label[MAX_PATH_UNITS];
    if (reserved || bytes > LIMIT || (bytes && !data))
        return INVALID;
    if (!from_ansi(name, label))
        return TOO_LONG;
    const Unit *value = name ? label : NULL;
    if (!bytes || (kind != 1 && kind != 2 && kind != 7))
        return RegSetValueExW(key, value, 0, kind, data, bytes);

    // Explicit lengths preserve embedded NULs in REG_MULTI_SZ.
    int n = MultiByteToWideChar(0, 0, data, bytes, NULL, 0);
    if (n <= 0 || (unsigned)n > LIMIT / sizeof(Unit))
        return INVALID;
    Unit *wide = HeapAlloc(GetProcessHeap(), 0, n * sizeof(Unit));
    if (!wide)
        return 8;
    long err = INVALID;
    if (MultiByteToWideChar(0, 0, data, bytes, wide, n) == n)
        err = RegSetValueExW(key, value, 0, kind, wide, n * sizeof(Unit));
    HeapFree(GetProcessHeap(), 0, wide);
    return err;
}

long API(RegCreateKeyExA, 36)
    RegCreateKeyExA(Handle key, const char *name, unsigned reserved, char *cls, unsigned options,
                    unsigned access, void *security, Handle *out, unsigned *disp) {
    Unit path[MAX_PATH_UNITS];
    if (reserved)
        return INVALID;
    if (cls && *cls)
        return UNSUPPORTED;
    if (!from_ansi(name, path))
        return TOO_LONG;
    return RegCreateKeyExW(key, name ? path : NULL, 0, NULL, options, access, security, out, disp);
}

// The 16-bit forms open the key itself for an empty name.
long API(RegCreateKeyA, 12) RegCreateKeyA(Handle key, const char *name, Handle *out) {
    return out ? RegCreateKeyExA(key, name ? name : "", 0, NULL, 0, 0x02000000, NULL, out, NULL) : INVALID;
}
#ifdef _M_IX86
long API(RegCreateKeyW, 12) RegCreateKeyW(Handle key, const Unit *name, Handle *out) {
    static const Unit none[1];
    return out ? RegCreateKeyExW(key, name ? name : none, 0, NULL, 0, 0x02000000, NULL, out, NULL) : INVALID;
}
// The registry of this computer is its own remote registry. There is no
// service that reaches another one.
static long connect_registry(int local, Handle root, Handle *out) {
    if (!out) return 87;
    if (!local) return 53; // ERROR_BAD_NETPATH
    if (root != (Handle)0x80000002u && root != (Handle)0x80000003u) return 6;
    *out = root;
    return 0;
}
long API(RegConnectRegistryA, 12) RegConnectRegistryA(const char *machine, Handle root, Handle *out) {
    return connect_registry(!machine || !*machine, root, out);
}
long API(RegConnectRegistryW, 12) RegConnectRegistryW(const uint16_t *machine, Handle root, Handle *out) {
    return connect_registry(!machine || !*machine, root, out);
}
#endif
long API(RegOpenKeyExA, 20)
    RegOpenKeyExA(Handle key, const char *name, unsigned options, unsigned access, Handle *out) {
    Unit path[MAX_PATH_UNITS];
    return from_ansi(name, path)
               ? RegOpenKeyExW(key, name ? path : NULL, options, access, out) : TOO_LONG;
}

long API(RegOpenKeyA, 12) RegOpenKeyA(Handle key, const char *name, Handle *out) {
    Unit path[MAX_PATH_UNITS];
    return from_ansi(name, path) ? RegOpenKeyW(key, name ? path : NULL, out) : TOO_LONG;
}

static long query_ansi(Handle key, const Unit *path, const Unit *name, unsigned flags,
                       unsigned *type, void *data, unsigned *bytes, int get) {
    if (data && !bytes)
        return INVALID;
    unsigned kind = 0, size = 0, cap = data ? *bytes : 0;
    long err = get ? RegGetValueW(key, path, name, flags & ~0x20000000u, &kind, NULL, &size)
                   : RegQueryValueExW(key, name, NULL, &kind, NULL, &size);
    if (err)
        return err;
    if (size > LIMIT + 4) // RegGetValueW can append two UTF-16 terminators
        return MORE;
    if (type)
        *type = kind;
    if (!bytes)
        return 0;
    Unit *buffer = HeapAlloc(GetProcessHeap(), 8, size + 4);
    if (!buffer)
        return 8;
    unsigned actual = kind;
    err = get ? RegGetValueW(key, path, name, flags & ~0x20000000u, &actual, buffer, &size)
              : RegQueryValueExW(key, name, NULL, &actual, buffer, &size);
    if (!err && actual != kind)
        err = MORE;
    if (!err && (kind == 1 || kind == 2 || kind == 7)) {
        if (size & 1)
            err = CORRUPT;
        else {
            unsigned count = size / 2;
            int n = count ? WideCharToMultiByte(0, 0, buffer, count, NULL, 0, NULL, NULL) : 0;
            *bytes = n;
            if (count && !n)
                err = CORRUPT;
            else if (data && cap < (unsigned)n)
                err = MORE;
            else if (data && n && !WideCharToMultiByte(0, 0, buffer, count, data, n, NULL, NULL))
                err = CORRUPT;
        }
    } else if (!err) {
        *bytes = size;
        if (data && cap < size)
            err = MORE;
        else if (data && size)
            copy(data, buffer, size);
    }
    HeapFree(GetProcessHeap(), 0, buffer);
    return err;
}

long API(RegGetValueA, 28) RegGetValueA(Handle h, const char *path, const char *name, unsigned flags,
                                        unsigned *type, void *data, unsigned *bytes) {
    Unit key[MAX_PATH_UNITS], label[MAX_PATH_UNITS];
    unsigned cap = data && bytes ? *bytes : 0;
    long err = !from_ansi(path, key) || !from_ansi(name, label)
                   ? TOO_LONG
                   : query_ansi(h, path ? key : NULL, name ? label : NULL, flags, type, data, bytes, 1);
    if (err && (flags & 0x20000000))
        for (unsigned i = 0; i < cap; i++)
            ((uint8_t *)data)[i] = 0;
    return err;
}
long API(RegQueryValueExA, 24) RegQueryValueExA(Handle h, const char *name, unsigned *reserved,
                                                unsigned *type, void *data, unsigned *bytes) {
    Unit label[MAX_PATH_UNITS];
    if (reserved)
        return INVALID;
    return from_ansi(name, label)
               ? query_ansi(h, NULL, name ? label : NULL, 0, type, data, bytes, 0) : TOO_LONG;
}
// Legacy queries distinguish a missing key from an existing key with no
// unnamed value. In the latter case the default string is empty.
static long legacy_query(Handle h, const Unit *path, void *data, unsigned *size, int ansi) {
    if (data && !size) return INVALID;
    Handle opened = 0;
    if (path && *path) {
        long err = open_key(h, path, ACCESS_QUERY, 0, &opened, NULL);
        if (err) return err;
        h = opened;
    }
    unsigned cap = data ? *size : 0;
    long err = ansi ? RegQueryValueExA(h, NULL, NULL, NULL, data, size)
                    : RegQueryValueExW(h, NULL, NULL, NULL, data, size);
    if (opened) RegCloseKey(opened);
    if (err != MISSING) return err;
    unsigned required = ansi ? 1 : sizeof(Unit);
    if (size) *size = required;
    if (data && cap < required) return MORE;
    if (data) __builtin_memset(data, 0, required);
    return 0;
}
long API(RegQueryValueW, 16) RegQueryValueW(Handle h, const Unit *path, Unit *value, unsigned *size) {
    return legacy_query(h, path, value, size, 0);
}
long API(RegQueryValueA, 16) RegQueryValueA(Handle h, const char *path, char *value, unsigned *size) {
    Unit key[MAX_PATH_UNITS];
    return from_ansi(path, key) ? legacy_query(h, path ? key : NULL, value, size, 1) : TOO_LONG;
}
long API(RegDeleteValueA, 8) RegDeleteValueA(Handle h, const char *name) {
    Unit label[MAX_PATH_UNITS];
    return from_ansi(name, label) ? RegDeleteValueW(h, name ? label : NULL) : TOO_LONG;
}
// Delegate legacy enumeration to the same snapshot and access checks as
// RegEnumKeyExW. ANSI buffer lengths count bytes, not UTF-16 code units.
long API(RegEnumKeyW, 16) RegEnumKeyW(Handle h, unsigned index, Unit *name, unsigned capacity) {
    return RegEnumKeyExW(h, index, name, &capacity, NULL, NULL, NULL, NULL);
}
long API(RegEnumKeyExA, 32)
    RegEnumKeyExA(Handle h, unsigned index, char *name, unsigned *bytes, unsigned *reserved,
                  char *cls, unsigned *class_bytes, unsigned *last_write) {
    if (!name || !bytes || reserved || (cls && !class_bytes))
        return INVALID;
    Unit label[MAX_PATH_UNITS];
    unsigned count = MAX_PATH_UNITS, stamp[2];
    long err = RegEnumKeyExW(h, index, label, &count, NULL, NULL, NULL, last_write ? stamp : NULL);
    if (err)
        return err;
    int n = WideCharToMultiByte(0, 0, label, count + 1, NULL, 0, NULL, NULL);
    if (!n)
        return CORRUPT;
    if ((unsigned)n > *bytes || (cls && !*class_bytes))
        return MORE;
    if (!WideCharToMultiByte(0, 0, label, count + 1, name, n, NULL, NULL))
        return CORRUPT;
    *bytes = n - 1;
    // The WXE registry backend only stores empty class strings.
    if (cls)
        *cls = 0;
    if (class_bytes)
        *class_bytes = 0;
    if (last_write)
        copy(last_write, stamp, sizeof stamp);
    return 0;
}
long API(RegEnumKeyA, 16) RegEnumKeyA(Handle h, unsigned index, char *name, unsigned capacity) {
    return RegEnumKeyExA(h, index, name, &capacity, NULL, NULL, NULL, NULL);
}

long API(RegEnumValueA, 32)
    RegEnumValueA(Handle h, unsigned index, char *name, unsigned *units, unsigned *reserved,
                  unsigned *type, void *data, unsigned *bytes) {
    if (!name || !units || reserved || (data && !bytes))
        return INVALID;
    Unit label[MAX_PATH_UNITS];
    unsigned count = MAX_PATH_UNITS;
    long err = RegEnumValueW(h, index, label, &count, NULL, NULL, NULL, NULL);
    if (err)
        return err;
    int n = WideCharToMultiByte(0, 0, label, count + 1, NULL, 0, NULL, NULL);
    if (!n)
        return CORRUPT;
    if ((unsigned)n > *units)
        return MORE;
    if (!WideCharToMultiByte(0, 0, label, count + 1, name, n, NULL, NULL))
        return CORRUPT;
    *units = n - 1;
    return query_ansi(h, NULL, label, 0, type, data, bytes, 0);
}

#include "registry_hive.h"
#include "win32/sip_registry.h"
#ifdef _WIN64 // ntdll.dll exports these under their own names.
#define NtOpenKeyEx WxeKeyNtOpenKeyEx
#define NtCreateKey WxeKeyNtCreateKey
#define NtClose WxeKeyNtClose
#define NtDeleteKey WxeKeyNtDeleteKey
#define NtFlushKey WxeKeyNtFlushKey
#define NtSetValueKey WxeKeyNtSetValueKey
#define NtDeleteValueKey WxeKeyNtDeleteValueKey
#define NtQueryValueKey WxeKeyNtQueryValueKey
#define NtQueryKey WxeKeyNtQueryKey
#define NtEnumerateValueKey WxeKeyNtEnumerateValueKey
#define NtEnumerateKey WxeKeyNtEnumerateKey
#define NtNotifyChangeKey WxeKeyNtNotifyChangeKey
#endif
#include "win32/nt_registry.h"
#ifndef _M_IX86
#include "registry_transaction.h"
#include "win32/nt_object.h"
#endif
#ifdef _WIN64
#undef NtOpenKeyEx
#undef NtCreateKey
#undef NtClose
#undef NtDeleteKey
#undef NtFlushKey
#undef NtSetValueKey
#undef NtDeleteValueKey
#undef NtQueryValueKey
#undef NtQueryKey
#undef NtEnumerateValueKey
#undef NtEnumerateKey
#undef NtNotifyChangeKey
NTDLL unsigned NtFlushKey(Handle);
NTDLL unsigned NtSetValueKey(Handle, const NtKeyString *, unsigned, unsigned, const void *, unsigned);
NTDLL unsigned NtDeleteValueKey(Handle, const NtKeyString *);
NTDLL unsigned NtQueryValueKey(Handle, const NtKeyString *, unsigned, void *, unsigned, unsigned *);
NTDLL unsigned NtQueryKey(Handle, unsigned, void *, unsigned, unsigned *);
NTDLL unsigned NtEnumerateValueKey(Handle, unsigned, unsigned, void *, unsigned, unsigned *);
NTDLL unsigned NtEnumerateKey(Handle, unsigned, unsigned, void *, unsigned, unsigned *);
NTDLL unsigned NtNotifyChangeKey(Handle, Handle, void *, void *, uintptr_t *, unsigned, uint8_t, void *, unsigned, uint8_t);
#endif
#include "win32/registry_api.h"
#include "win32/registry_shell.h"
