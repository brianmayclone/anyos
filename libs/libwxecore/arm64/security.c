// SPDX-License-Identifier: MIT
// HKCU/HKLM keys on the WXE hive service and volatile volume. The
// native provisioning tools and all guest processes use the same path ABI.
#include <stdint.h>
#include <stddef.h>
#include "../win32/administrator.h"
extern void SetLastError(unsigned);

typedef uintptr_t Handle;
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
#define EXPORT __declspec(dllexport)
IMPORT unsigned WxeRegistryStore(const void *);
IMPORT int WxeCurrentPrincipal(unsigned *);
IMPORT Unit RtlUpcaseUnicodeChar(Unit);
extern Handle GetProcessHeap(void);
extern void *HeapAlloc(Handle, unsigned, size_t);
extern int HeapFree(Handle, unsigned, void *);
extern unsigned GetLastError(void);
extern unsigned ExpandEnvironmentStringsW(const Unit *, Unit *, unsigned);

#define registry_store WxeRegistryStore
#define wxe_uppercase RtlUpcaseUnicodeChar
#include "security_shared.h"

static unsigned length(const Unit *s) {
    unsigned n = 0;
    while (s[n]) ++n;
    return n;
}

static long ensure(const Unit *path, unsigned *created) {
    StoreCall call = {.op = STORE_MAKE};
    unsigned err = store_call(&call, path) == ~0u ? GetLastError() : 0;
    if (created) *created = !err;
    return err == 183 ? 0 : err;
}

static long resolve(Handle h, const Unit *name, unsigned access, int create, Key *key,
                    unsigned *disposition) {
    int err = lookup(h, key);
    if (err) return err;
    if (key->root != MACHINE && key->root != USER) return UNSUPPORTED;
    unsigned view = access & (VIEW_32 | VIEW_64);
    if (view == (VIEW_32 | VIEW_64)) return INVALID;
    if (!name) name = L"";
    if (create && *name && !(key->access & ACCESS_CREATE)) return DENIED;
    if (key->root == MACHINE && view && view != key->view && *key->path) return UNSUPPORTED;
    if (view) key->view = view;
    unsigned n = length(key->path), fresh = 0;
    if (!n) {
        copy(key->path, disk_root, sizeof disk_root);
        n = ROOT_UNITS;
        append(key->path, &n, '\\');
        hex(key->path, &n, key->root, 8);
        if (key->root == USER) {
            unsigned uid;
            if (!principal(&uid)) return DENIED;
            append(key->path, &n, '-');
            hex(key->path, &n, uid, 8);
        } else {
            append(key->path, &n, key->view == VIEW_32 ? '3' : '6');
        }
        if (create && (err = ensure(key->path, &fresh))) return err;
    }
    while (*name) {
        if (*name == '\\') return INVALID;
        const Unit *part = name;
        control_set(key, &part);
        const Unit *spelling = part;
        unsigned start = n;
        if ((err = component(key->path, &n, &part, 0))) return err;
        unsigned disposition_part;
        err = key_component(key, start + 1, spelling, create, &disposition_part);
        if (err) return err;
        fresh = disposition_part == 1;
        while (*name && *name != '\\') ++name;
        if (*name) ++name;
    }
    if (!create && !is_directory(key->path)) return MISSING;
    if (disposition) *disposition = fresh ? 1 : 2;
    key->access = access & 0x02000000 ? 0xf003f : access; // MAXIMUM_ALLOWED
    return 0;
}

static long open_key(Handle h, const Unit *name, unsigned access, int create, Handle *out,
                     unsigned *disposition) {
    if (!out) return INVALID;
    *out = 0;
    Key key;
    long err = resolve(h, name, access, create, &key, disposition);
    return err ? err : publish(&key, out);
}

EXPORT long RegCreateKeyExW(Handle h, const Unit *name, unsigned reserved, Unit *class_name,
                            unsigned options, unsigned access, void *security, Handle *out,
                            unsigned *disposition) {
    if (reserved || !name) return INVALID;
    if (options > 1 || security || (class_name && *class_name)) return UNSUPPORTED;
    return open_key(h, name, access, options ? VOLATILE : 1, out, disposition);
}
EXPORT long RegOpenKeyExW(Handle h, const Unit *name, unsigned options, unsigned access, Handle *out) {
    if (options) return UNSUPPORTED;
    return open_key(h, name, access, 0, out, NULL);
}
EXPORT long RegOpenCurrentUser(unsigned access, Handle *out) {
    return RegOpenKeyExW(USER, NULL, 0, access, out);
}
EXPORT long RegOpenKeyW(Handle h, const Unit *name, Handle *out) {
    return RegOpenKeyExW(h, name, 0, 0x20019, out);
}
EXPORT long RegCreateKeyW(Handle h, const Unit *name, Handle *out) {
    return open_key(h, name, 0xf003f, 1, out, NULL);
}
EXPORT long RegCloseKey(Handle h) { return root_id(h) ? 0 : close_key(h); }

static long value_path(Key *key, Handle h, const Unit *name, unsigned need) {
    int err = root_id(h) ? resolve(h, NULL, need, 0, key, NULL) : lookup(h, key);
    if (err) return err;
    if (!(key->access & need)) return DENIED;
    if (!name) name = L"";
    unsigned start = length(key->path), n = start;
    const Unit *spelling = name;
    if ((err = component(key->path, &n, &name, 1))) return err;
    if (!key->temporary) spell(key->path + start + 2, spelling);
    return 0;
}

EXPORT long RegSetValueExW(Handle h, const Unit *name, unsigned reserved, unsigned type,
                           const void *data, unsigned bytes) {
    if (reserved || bytes > LIMIT || (bytes && !data)) return INVALID;
    Key key;
    long err = value_path(&key, h, name, ACCESS_SET);
    if (err) return err;
    if (key.temporary) return volatile_put(&key, type, data, bytes);
    StoreCall call = {.op = STORE_PUT, .data = {(Handle)&type, (Handle)data}, .size = {4, bytes}};
    if (store_call(&call, key.path) == ~0u) return GetLastError();
    unspell(key.path + ROOT_UNITS);
    close_cursors(0, key.path, 0);
    return 0;
}

EXPORT long RegQueryValueExW(Handle h, const Unit *name, unsigned *reserved, unsigned *type,
                             void *data, unsigned *bytes) {
    if (reserved || (data && !bytes)) return INVALID;
    Key key;
    long err = value_path(&key, h, name, ACCESS_QUERY);
    if (err) return err;
    if (key.temporary) return volatile_get(&key, type, data, bytes);
    // Read the type and bytes together, so a concurrent write cannot split
    // them. Preserve the caller's data on ERROR_MORE_DATA.
    unsigned cap = data ? *bytes : 0;
    if (cap > LIMIT) cap = LIMIT;
    unsigned local[64];
    unsigned *record = cap + 4 <= sizeof local ? local : HeapAlloc(GetProcessHeap(), 0, cap + 4);
    if (!record) return 8;
    StoreCall call = {.op = STORE_GET, .out = (Handle)record, .room = cap + 4};
    unsigned n = store_call(&call, key.path);
    if (n == ~0u) err = GetLastError();
    else if (n < 4) err = CORRUPT;
    else {
        if (type) *type = record[0];
        if (bytes) *bytes = n - 4;
        if (data && n - 4 > cap) err = MORE;
        else if (data) copy(data, record + 1, n - 4);
    }
    if (record != local) HeapFree(GetProcessHeap(), 0, record);
    return err;
}

EXPORT long RegDeleteValueW(Handle h, const Unit *name) {
    Key key;
    long err = value_path(&key, h, name, ACCESS_SET);
    if (err) return err;
    if (key.temporary) {
        if (!DeleteFileW(key.path)) return GetLastError();
        changed(key.path, 4);
        return 0;
    }
    StoreCall call = {.op = STORE_REMOVE};
    if (store_call(&call, key.path) == ~0u) return GetLastError();
    unspell(key.path + ROOT_UNITS);
    close_cursors(0, key.path, 0);
    return 0;
}
EXPORT long RegDeleteKeyExW(Handle h, const Unit *name, unsigned view, unsigned reserved) {
    if (!name || !*name || reserved || (view & ~(VIEW_32 | VIEW_64))) return INVALID;
    Key key;
    long err = resolve(h, name, view, 0, &key, NULL);
    if (err) return err;
    if (!key_rmdir(key.path)) return GetLastError();
    close_cursors(0, key.path, 1);
    return 0;
}
EXPORT long RegDeleteKeyW(Handle h, const Unit *name) { return RegDeleteKeyExW(h, name, 0, 0); }
EXPORT long RegFlushKey(Handle h) {
    Key key;
    long err = resolve(h, NULL, 0, 0, &key, NULL);
    if (err) return err;
    if (key.temporary) return 0;
    StoreCall call = {.op = STORE_FLUSH};
    return store_call(&call, key.path) == ~0u ? GetLastError() : 0;
}

// The common RegGetValue and ANSI functions expect a complete counted
// value. Reserve space for two terminators without modifying hive data.
static long get_value(Handle h, const Unit *name, unsigned flags, unsigned *type,
                      void *data, unsigned *bytes) {
    unsigned local[128], size = sizeof local - 4, kind;
    unsigned *record = local;
    long err = RegQueryValueExW(h, name, NULL, &kind, record, &size);
    if (err == MORE && size <= LIMIT) {
        record = HeapAlloc(GetProcessHeap(), 0, size + 4);
        if (!record) return 8;
        err = RegQueryValueExW(h, name, NULL, &kind, record, &size);
    }
    if (!err) {
        int expand = kind == 2 && !(flags & 0x10000000);
        if (expand) kind = 1;
        err = value_filter(kind, flags);
        if (!err) {
            if (type) *type = kind;
            if (kind == 1 || kind == 2 || kind == 7) {
                err = get_string((Unit *)record, kind, size, expand, data, bytes);
            } else {
                if (data && *bytes < size) err = MORE;
                else if (data) copy(data, record, size);
                if (bytes) *bytes = size;
            }
        }
    }
    if (record != local) HeapFree(GetProcessHeap(), 0, record);
    return err;
}

#define API(name, n) EXPORT
#define OS extern
#include "registry_lists.h"
#include "security_values.h"
