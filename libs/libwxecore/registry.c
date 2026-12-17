// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ registry. Handles are process local. Keys and typed
// values live in the WXE filesystem, never in the host registry.
#include <stdint.h>
#include <stddef.h>
typedef uint16_t Unit;
typedef uintptr_t Handle;
#ifdef _M_IX86
#include "win32/runtime.h"
#define API(name, n) WIN(name, n)
#define OS __stdcall

#else
#define API(name, n) __declspec(dllexport)
#define OS __declspec(dllimport)
OS int WxeCurrentPrincipal(unsigned *);
#endif
int __stdcall GetVersionExW(unsigned *);
extern Unit wxe_uppercase(Unit);
OS unsigned GetLastError(void);
OS unsigned GetFileAttributesW(const Unit *);
OS int CreateDirectoryW(const Unit *, const void *);
OS Handle CreateFileW(const Unit *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
OS int ReadFile(Handle, void *, unsigned, unsigned *, void *);
OS int WriteFile(Handle, const void *, unsigned, unsigned *, void *);
OS int GetFileSizeEx(Handle, uint64_t *);
OS int CloseHandle(Handle);
OS int DeleteFileW(const Unit *);
OS int MoveFileExW(const Unit *, const Unit *, unsigned);
OS unsigned GetTempFileNameW(const Unit *, const Unit *, unsigned, Unit *);

enum {
    MISSING = 2,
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
    VIEW_64 = 0x100,
    VIEW_32 = 0x200,
    BASE = 0x53000000,
    MAX_PATH_UNITS = 480,
    SLOTS = 64,
    LIMIT = 1024 * 1024
};
#define MACHINE 0x80000002u
#define USER 0x80000001u

typedef struct {
    Unit path[MAX_PATH_UNITS];
    unsigned root, access, view;
    int system;
} Key;
static struct {
    unsigned id;
    Key key;
} keys[SLOTS];
static unsigned sequence;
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
        out->system = 0;
        return 0;
    }
    if (h < BASE || h >= BASE + 0x1000000)
        return INVALID_HANDLE;
    unsigned slot = (unsigned)h % SLOTS, expected = (unsigned)h;
    while (
        !__atomic_compare_exchange_n(&keys[slot].id, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {
        if (expected != 1)
            return INVALID_HANDLE;
        expected = (unsigned)h;
        __asm__ volatile("pause");
    }
    copy(out, &keys[slot].key, sizeof *out);
    __atomic_store_n(&keys[slot].id, (unsigned)h, __ATOMIC_RELEASE);
    return 0;
}
static int publish(const Key *key, Handle *out) {
    for (unsigned n = 0; n < SLOTS; n++) {
        unsigned id = BASE + (__atomic_fetch_add(&sequence, 1, __ATOMIC_RELAXED) & 0xffffff);
        unsigned slot = id % SLOTS, expected = 0;
        if (!__atomic_compare_exchange_n(&keys[slot].id, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            continue;
        copy(&keys[slot].key, key, sizeof *key);
        __atomic_store_n(&keys[slot].id, id, __ATOMIC_RELEASE);
        *out = id;
        return 0;
    }
    return 4;
}
long API(RegCloseKey, 4) RegCloseKey(Handle h) {
    if (root_id(h))
        return 0;
    if (h < BASE || h >= BASE + 0x1000000)
        return INVALID_HANDLE;
    unsigned expected = (unsigned)h;
    while (!__atomic_compare_exchange_n(&keys[h % SLOTS].id, &expected, 0, 0, __ATOMIC_RELEASE,
                                        __ATOMIC_RELAXED)) {
        if (expected != 1)
            return INVALID_HANDLE;
        expected = (unsigned)h;
        __asm__ volatile("pause");
    }
    return 0;
}

static int equal(const Unit *a, const Unit *b) {
    while (*a && wxe_uppercase(*a) == wxe_uppercase(*b)) {
        a++;
        b++;
    }
    return *a == *b;
}
static const Unit system_key[] = L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
static int version_value(const Unit *name, unsigned *type, void *data, unsigned *bytes) {
    unsigned info[71], n, kind;
    info[0] = sizeof info;
    if (!GetVersionExW(info))
        return INVALID;
    const void *value;
    Unit digits[11];
    if (equal(name, L"CurrentMajorVersionNumber") || equal(name, L"CurrentMinorVersionNumber")) {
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
// Escape punctuation, separators and trailing dots before touching the
// filesystem. Key and value names occupy disjoint namespaces.
static int component(Unit *path, unsigned *pos, const Unit **src, int value) {
    unsigned start = *pos;
    if (append(path, pos, '\\') || append(path, pos, value ? 'V' : 'K'))
        return TOO_LONG;
    while (**src && (value || **src != '\\')) {
        Unit c = wxe_uppercase(*(*src)++);
        if ((c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-') {
            if (append(path, pos, c))
                return TOO_LONG;
        } else if (append(path, pos, '~') || hex(path, pos, c, 4))
            return TOO_LONG;
        if (*pos - start > 250)
            return TOO_LONG;
    }
    return 0;
}
static int directory(Unit *path) {
    if (CreateDirectoryW(path, NULL))
        return 0;
    unsigned error = GetLastError();
    if (error != 183)
        return error ? (int)error : DENIED;
    unsigned attr = GetFileAttributesW(path);
    return attr != ~0u && (attr & 16) ? 0 : DENIED;
}

static int open_key(Handle h, const Unit *name, unsigned access, int create, Handle *out, unsigned *disp) {
    if (!out || ((access & 0x300) == 0x300))
        return INVALID;
    *out = 0;
    Key key;
    int err = lookup(h, &key);
    if (err)
        return err;
    if (!name)
        name = L"";
    if (create && !(key.access & ACCESS_CREATE))
        return DENIED;
    if (!root_id(h) && (access & 7 & ~key.access))
        return DENIED;
    if (access & 0x300) {
        if (*key.path && key.view != (access & 0x300))
            return INVALID;
        key.view = access & 0x300;
    }
    key.access = access;
    unsigned uid;
    if (!principal(&uid))
        return DENIED;
    if (key.root != USER && (create || (access & 6)) && uid != 0)
        return DENIED;
    int subkey = *name != 0;
    int system = key.root == MACHINE && !key.path[0] && equal(name, system_key);
    if (system && (create || (access & 6)))
        return DENIED;
    if (*name)
        key.system = system;
    Unit *path = key.path;
    unsigned n = 0;
    if (!*path) {
        const Unit *root = L"C:\\Windows\\WXERegistry";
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
        // HKCU is shared between views. Separate software registrations
        // for the two architectures live under HKLM.
        if (key.root == MACHINE)
            append(path, &n, key.view == VIEW_64 ? '6' : '3');
        if (create && (err = directory(path)))
            return err;
    } else
        while (path[n])
            n++;
    unsigned disposition = 2;
    while (*name) {
        if (*name == '\\')
            return INVALID;
        if ((err = component(path, &n, &name, 0)))
            return err;
        if (*name)
            name++;
        if (create) {
            if (CreateDirectoryW(path, NULL))
                disposition = 1;
            else if (GetLastError() == 183)
                disposition = 2;
            else
                return (int)GetLastError();
        }
    }
    if (!key.system && subkey && !create) {
        unsigned attrs = GetFileAttributesW(path);
        if (attrs == ~0u || !(attrs & 16))
            return MISSING;
    }
    err = publish(&key, out);
    if (!err && disp)
        *disp = disposition;
    return err;
}
long API(RegOpenKeyExW, 20)
    RegOpenKeyExW(Handle key, const Unit *name, unsigned options, unsigned access, Handle *out) {
    if (options)
        return UNSUPPORTED;
    return open_key(key, name, access, 0, out, NULL);
}
long API(RegOpenKeyW, 12) RegOpenKeyW(Handle key, const Unit *name, Handle *out) {
    return open_key(key, name, 0x20019, 0, out, NULL);
}
long API(RegCreateKeyExW, 36)
    RegCreateKeyExW(Handle key, const Unit *name, unsigned reserved, Unit *cls, unsigned options,
                    unsigned access, void *security, Handle *out, unsigned *disp) {
    if (reserved)
        return INVALID;
    if (options || security || (cls && *cls))
        return UNSUPPORTED;
    return open_key(key, name, access, 1, out, disp);
}

static int value_path(Key *key, const Unit *name, unsigned need) {
    if (!(key->access & need))
        return DENIED;
    if (!key->path[0])
        return need == ACCESS_QUERY ? MISSING : UNSUPPORTED;
    if (key->system && need != ACCESS_QUERY)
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
long API(RegQueryValueExW, 24) RegQueryValueExW(Handle h, const Unit *name, unsigned *reserved,
                                                unsigned *type, void *data, unsigned *bytes) {
    if (reserved || (data && !bytes))
        return INVALID;
    Key key;
    int err = resolve(h, &key, ACCESS_QUERY);
    if (err || (err = value_path(&key, name, ACCESS_QUERY)))
        return err;
    if (key.system)
        return version_value(name ? name : L"", type, data, bytes);
    Handle file = CreateFileW(key.path, 0x80000000u, 7, NULL, 3, 0, 0);
    if (file == (Handle)-1)
        return (long)GetLastError();
    uint64_t len = 0;
    unsigned kind, got = 0;
    if (!GetFileSizeEx(file, &len) || len < 4 || len > LIMIT + 4 || !ReadFile(file, &kind, 4, &got, NULL) ||
        got != 4)
        err = CORRUPT;
    else {
        unsigned n = (unsigned)len - 4, cap = data ? *bytes : 0;
        if (type)
            *type = kind;
        if (bytes)
            *bytes = n;
        if (data && cap < n)
            err = MORE;
        else if (data && n && (!ReadFile(file, data, n, &got, NULL) || got != n))
            err = CORRUPT;
    }
    CloseHandle(file);
    return err;
}

long API(RegSetValueExW, 24) RegSetValueExW(Handle h, const Unit *name, unsigned reserved, unsigned kind,
                                            const void *data, unsigned n) {
    if (reserved || n > LIMIT || (n && !data))
        return INVALID;
    Key key;
    int err = resolve(h, &key, ACCESS_SET);
    if (err || (err = value_path(&key, name, ACCESS_SET)))
        return err;
    // Flush an entire value before exposing it at the destination.
    Unit temp[260];
    if (!GetTempFileNameW(L"C:\\Windows\\Temp", L"REG", 0, temp))
        return (long)GetLastError();
    Handle file = CreateFileW(temp, 0x40000000u, 0, NULL, 3, 0, 0);
    if (file == (Handle)-1)
        err = DENIED;
    else {
        unsigned wrote = 0;
        if (!WriteFile(file, &kind, 4, &wrote, NULL) || wrote != 4 ||
            (n && (!WriteFile(file, data, n, &wrote, NULL) || wrote != n)))
            err = 29;
        if (!CloseHandle(file))
            err = 29;
    }
    if (!err && !MoveFileExW(temp, key.path, 9))
        err = DENIED;
    if (err)
        DeleteFileW(temp);
    return err;
}
long API(RegDeleteValueW, 8) RegDeleteValueW(Handle h, const Unit *name) {
    Key key;
    int err = resolve(h, &key, ACCESS_SET);
    if (err || (err = value_path(&key, name, ACCESS_SET)))
        return err;
    return DeleteFileW(key.path) ? 0 : (long)GetLastError();
}

long API(RegGetValueW, 28) RegGetValueW(Handle h, const Unit *path, const Unit *name, unsigned flags,
                                        unsigned *type, void *data, unsigned *bytes) {
    unsigned cap = (data && bytes) ? *bytes : 0;
    Handle opened = 0;
    int err = 0;
    if ((data && !bytes) || (flags & ~0x3003ffffu) || (flags & 0x30000) == 0x30000)
        err = INVALID;
    if (!err && path && *path) {
        err = open_key(h, path, ACCESS_QUERY | ((flags >> 8) & 0x300), 0, &opened, NULL);
        h = opened;
    }
    unsigned kind = 0, n = 0;
    if (!err)
        err = RegQueryValueExW(h, name, NULL, &kind, NULL, &n);
    if (!err) {
        unsigned mask = kind == 0    ? 1
                        : kind == 1  ? 2
                        : kind == 2  ? 4
                        : kind == 3  ? 8
                        : kind == 4  ? 16
                        : kind == 7  ? 32
                        : kind == 11 ? 64
                                     : 0;
        if ((flags & 0xffff) && !(flags & mask))
            err = 1630;
        else if (kind == 2 && !(flags & 0x10000000))
            err = UNSUPPORTED;
        else {
            if (type)
                *type = kind;
            if (bytes)
                *bytes = n;
            if (data && cap < n)
                err = MORE;
            else if (data)
                err = RegQueryValueExW(h, name, NULL, type, data, bytes);
        }
    }
    if (opened)
        RegCloseKey(opened);
    if (err && (flags & 0x20000000))
        for (unsigned i = 0; i < cap; i++)
            ((uint8_t *)data)[i] = 0;
    return err;
}
