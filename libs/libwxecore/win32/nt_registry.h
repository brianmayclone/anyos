// SPDX-License-Identifier: MIT
// The registry of ntdll. As on Windows, every Reg function goes through these
// entry points, so that a program which hooks them sees all accesses.
#define NT_API(name, n) __attribute__((noinline)) API(name, n)
#ifndef _M_IX86
#include "dispatcher.h"
OS unsigned WxeNtClose(Handle);
#endif
extern int wxe_rpc_thread_identity(unsigned *);
extern int wxe_thread_only_names(void);
static const unsigned NT_PENDING = 0x103,
                      NT_OVERFLOW = 0x80000005,
                      NT_NO_MORE = 0x8000001a,
                      NT_BAD_CLASS = 0xc0000003,
                      NT_BAD_HANDLE = 0xc0000008,
                      NT_BAD_ARG = 0xc000000d,
                      NT_NO_MEMORY = 0xc0000017,
                      NT_DENIED = 0xc0000022,
                      NT_TOO_SMALL = 0xc0000023,
                      NT_BAD_NAME = 0xc0000033,
                      NT_NO_PATH = 0xc000003a,
                      NT_UNSUPPORTED = 0xc00000bb,
                      NT_NAME_TOO_LONG = 0xc0000106;

static unsigned key_status(long err) {
    switch (err) {
    case 0: return 0;
    case MISSING: return 0xc0000034;
    case PATH_NOT_FOUND: return NT_NO_PATH;
    case INVALID: return NT_BAD_ARG;
    case DENIED: return NT_DENIED;
    case INVALID_HANDLE: return NT_BAD_HANDLE;
    case TOO_LONG: return NT_NAME_TOO_LONG;
    case MORE: return NT_OVERFLOW;
    case UNSUPPORTED: return NT_UNSUPPORTED;
    case 8: return NT_NO_MEMORY;
    case 259: return NT_NO_MORE;
    case 1018: return 0xc000017c; // STATUS_KEY_DELETED
    case 1021: return 0xc0000181;
    default: return 0xc0070000u | (unsigned)err; // NTSTATUS_FROM_WIN32
    }
}

static unsigned key_name(Unit *out, const NtKeyString *name) {
    if (!name || (name->length & 1) || name->length > name->capacity || (name->length && !name->buffer))
        return NT_BAD_ARG;
    unsigned n = name->length / 2;
    if (n >= MAX_PATH_UNITS) return NT_NAME_TOO_LONG;
    for (unsigned i = 0; i < n; ++i)
        if (!(out[i] = name->buffer[i])) return NT_BAD_ARG;
    out[n] = 0;
    return 0;
}

// Do not interpret a foreign SID as HKCU or allow the process identity to
// stand in for another RPC caller. A service that only names root stays itself.
static int key_caller(unsigned *uid) {
    unsigned caller;
    if (!principal(uid) || (wxe_rpc_thread_identity(&caller) && (caller & 65535) != *uid && !wxe_thread_only_names()))
        return 0;
    return 1;
}

static int key_prefix(const Unit **path, const Unit *prefix) {
    const Unit *p = *path;
    while (*prefix)
        if (wxe_uppercase(*p++) != wxe_uppercase(*prefix++)) return 0;
    *path = p;
    return 1;
}

// Split an absolute name into the hive and the rest.
static unsigned key_root(const Unit **path, unsigned uid, Handle *root) {
    static const Unit classes[] = L"_Classes";
    const Unit *name = *path;
    if (key_prefix(&name, L"\\Registry\\Machine")) {
        *root = MACHINE;
    } else if (key_prefix(&name, L"\\Registry\\User\\S-1-22-1-")) {
        if (*name < '0' || *name > '9') return NT_BAD_NAME;
        unsigned id = 0;
        while (*name >= '0' && *name <= '9') {
            id = id * 10 + *name++ - '0';
            if (id > 65535) return NT_DENIED;
        }
        if (id != uid) return NT_DENIED;
        *root = USER;
        // The classes of a user are a hive of their own, see HKCU\Software.
        if (key_prefix(&name, classes)) {
            if (*name && *name != '\\') return NT_NO_PATH;
            *path = name;
            return 1;
        }
    } else if (key_prefix(&name, L"\\Registry\\User")) {
        *root = 0x80000003u;
    } else if (key_prefix(&name, L"\\Registry\\WXE\\8000000")) {
        // The remaining predefined keys have hives without a Windows name.
        if (*name < '0' || *name > '6') return NT_NO_PATH;
        *root = 0x80000000u + *name++ - '0';
    } else return NT_NO_PATH;
    if (*name && *name++ != '\\') return NT_NO_PATH;
    *path = name;
    return 0;
}

static unsigned nt_key_open(Handle *result, unsigned access, const NtKeyAttributes *attrs,
                            unsigned options, unsigned *disposition, int create) {
    if (!result) return NT_BAD_ARG;
    *result = 0;
    Unit path[MAX_PATH_UNITS + 64];
    if (!attrs || attrs->length != sizeof *attrs) return NT_BAD_ARG;
    // Inheritance, case and links make no difference here: names never
    // depend on the case, and there are no links.
    if (attrs->security || (attrs->flags & ~0x3c2u) || (options & ~(create ? 0xdu : 0xcu)))
        return NT_UNSUPPORTED;
    unsigned uid;
    if (!key_caller(&uid)) return NT_DENIED;
    Handle root = attrs->root;
    const Unit *name = path;
    unsigned status;
    if (root) {
        if ((status = key_name(path, attrs->name))) return status;
        if (!handle_slot(root)) return NT_BAD_HANDLE;
        if (*name == '\\') return NT_BAD_NAME;
    } else {
        // Leave room to turn S-1-..._Classes into Software\Classes.
        static const Unit software[] = L"Software\\Classes";
        enum { FRONT = sizeof software / sizeof(Unit) - 1 };
        const NtKeyString *given = attrs->name;
        if (!given || (given->length & 1) || given->length > given->capacity || !given->buffer) return NT_BAD_ARG;
        unsigned n = given->length / 2;
        if (n >= MAX_PATH_UNITS + 64) return NT_NAME_TOO_LONG;
        for (unsigned i = 0; i < n; ++i)
            if (!(path[i] = given->buffer[i])) return NT_BAD_ARG;
        path[n] = 0;
        if ((status = key_root(&name, uid, &root)) > 1) return status;
        if (status) {
            // name follows a prefix that is longer than what comes back.
            Unit *front = path + (name - path) - FRONT;
            copy(front, software, FRONT * sizeof(Unit));
            name = front;
        }
        n = 0;
        while (name[n]) ++n;
        if (n >= MAX_PATH_UNITS) return NT_NAME_TOO_LONG;
    }
    static const unsigned generic[] = {0x20019, 0x20006, 0x20019, 0xf003f}; // read, write, execute, all
    int all = access & 0x2000000; // MAXIMUM_ALLOWED
    for (unsigned i = 0; i < 4; ++i)
        if (access & (0x80000000u >> i)) access |= generic[i];
    access &= 0x1f033fu;
    int kind = !create ? 0 : options & 1 ? VOLATILE : 1;
    int err = open_direct(root, name, all ? access | 0xf003f : access, kind, result, disposition);
    if (all && err == DENIED) err = open_direct(root, name, access | 0x20019, kind, result, disposition);
    return key_status(err);
}

unsigned NT_API(NtCreateKey, 28) NtCreateKey(Handle *out, unsigned access, const NtKeyAttributes *a,
        unsigned title, const NtKeyString *cls, unsigned options, unsigned *disposition) {
    if (title || (cls && cls->length)) return NT_UNSUPPORTED;
    return nt_key_open(out, access, a, options, disposition, 1);
}
unsigned NT_API(NtOpenKeyEx, 16) NtOpenKeyEx(Handle *out, unsigned access, const NtKeyAttributes *a,
        unsigned options) {
    return nt_key_open(out, access, a, options, NULL, 0);
}
unsigned NT_API(NtOpenKey, 12) NtOpenKey(Handle *out, unsigned access, const NtKeyAttributes *a) {
    return nt_key_open(out, access, a, 0, NULL, 0);
}

// The absolute name of an open key, for NtOpenKey. Returns its length.
static unsigned full_name(const Key *key, Unit out[MAX_PATH_UNITS + 64]) {
    unsigned n = 0, i = ROOT_UNITS + 9;
    const int app = in_app(key->path); // \REGISTRY\A\{id}
    const Unit *prefix = app ? L"\\REGISTRY\\A\\{" : key->root == MACHINE ? L"\\REGISTRY\\MACHINE" : key->root == USER
        ? L"\\REGISTRY\\USER\\S-1-22-1-" : key->root == 0x80000003u ? L"\\REGISTRY\\USER" : L"\\REGISTRY\\WXE\\8000000";
    while (*prefix) out[n++] = *prefix++;
    if (app) {
        for (i = ROOT_UNITS + 2; key->path[i] && key->path[i] != '\\'; ++i) out[n++] = key->path[i];
        out[n++] = '}';
    } else if (key->root == USER) {
        unsigned uid = 0, digits = 0;
        for (++i; key->path[i] && key->path[i] != '\\'; ++i)
            uid = uid * 16 + (key->path[i] > '9' ? key->path[i] - 'A' + 10 : key->path[i] - '0');
        Unit text[10];
        do text[digits++] = '0' + uid % 10;
        while (uid /= 10);
        while (digits) out[n++] = text[--digits];
    } else if (key->root != MACHINE && key->root != 0x80000003u) out[n++] = '0' + (key->root & 15);
    int narrow = key->root == MACHINE && key->path[i] == '3';
    const unsigned hive = n;
    while (key->path[i] && key->path[i] != '\\') ++i;
    while (key->path[i]) {
        out[n++] = '\\';
        i += 2; // the separator and the storage kind
        while (key->path[i] && key->path[i] != '\\') {
            Unit c = key->path[i++];
            if (c == '~' || c == '!') {
                unsigned digits = c == '~' ? 4 : 2;
                for (c = 0; digits--; ++i)
                    c = (Unit)(c << 4 | (key->path[i] > '9' ? key->path[i] - 'A' + 10 : key->path[i] - '0'));
            }
            out[n++] = c;
        }
        out[n] = 0;
        // The 32-bit view of these two has a name in the other one.
        if (narrow && (equal(out + hive, L"\\SOFTWARE\\CLASSES") ||
                       (equal(out + hive, L"\\SOFTWARE") && !match_prefix(key->path + i, L"\\KCLASSES")))) {
            for (const Unit *node = L"\\WOW6432NODE"; *node;) out[n++] = *node++;
            narrow = 0;
        }
    }
    out[n] = 0;
    return n;
}

// All results are a header, and a tail that is complete or left out.
static unsigned key_result(void *out, unsigned capacity, unsigned *needed, const void *header, unsigned size,
                           const void *tail, unsigned bytes) {
    *needed = size + bytes;
    if (capacity < size) return NT_TOO_SMALL;
    copy(out, header, size);
    if (capacity < size + bytes) return NT_OVERFLOW;
    copy((uint8_t *)out + size, tail, bytes);
    return 0;
}

typedef struct {
    unsigned written[2], title, class_offset, class_bytes;
    unsigned subkeys, longest_key, longest_class, values, longest_value, largest_size;
} FullKey;

static int full_key(const Key *key, FullKey *full) {
    Inventory inv = {0};
    int err = inventory(key, &inv, NULL);
    *full = (FullKey){.class_offset = sizeof *full, .subkeys = inv.subkeys, .longest_key = 2 * inv.longest_key,
                      .values = inv.values, .longest_value = 2 * inv.longest_value, .largest_size = inv.largest_size};
    copy(full->written, inv.written, sizeof inv.written);
    return err;
}

// The directory of a key only knows when an entry came or went. A value that is
// changed in place has the time in its own file.
static int last_write(const Key *key, unsigned written[2]) {
    unsigned metadata[9]; // WIN32_FILE_ATTRIBUTE_DATA
    written[0] = written[1] = 0;
    if (key->system || key->package) return 0;
    // A hive exists before its first key does.
    if (!key_times(key->path, metadata))
        return key->path[ROOT_UNITS + 9] && key->path[ROOT_UNITS + 10] ? MISSING : 0;
    copy(written, metadata + 5, 8);
    return 0;
}

enum { KEY_BASIC, KEY_NODE, KEY_FULL, KEY_NAME, KEY_CACHED, KEY_VIRTUALIZATION, KEY_TAGS = 7 };
unsigned NT_API(NtQueryKey, 20) NtQueryKey(Handle h, unsigned kind, void *out, unsigned capacity, unsigned *needed) {
    if (!needed || (capacity && !out)) return NT_BAD_ARG;
    if (kind > KEY_VIRTUALIZATION && kind != KEY_TAGS) return NT_BAD_CLASS;
    Key key;
    if (!handle_slot(h) || lookup(h, &key)) return NT_BAD_HANDLE;
    if (kind == KEY_TAGS || kind == KEY_VIRTUALIZATION) {
        unsigned value = kind == KEY_TAGS ? key.tags : 0;
        return key_result(out, capacity, needed, &value, 4, NULL, 0);
    }
    Unit name[MAX_PATH_UNITS + 64];
    unsigned n = full_name(&key, name), bytes = 2 * n;
    if (kind == KEY_NAME) return key_result(out, capacity, needed, &bytes, 4, name, bytes);
    if (!(key.access & ACCESS_QUERY)) return NT_DENIED;
    const Unit *leaf = name + n;
    while (leaf[-1] != '\\') --leaf;
    bytes = 2 * (unsigned)(name + n - leaf);
    unsigned time[2];
    FullKey full;
    int err = last_write(&key, time);
    if (err || (err = full_key(&key, &full))) return key_status(err);
    later(full.written, time);
    copy(time, full.written, sizeof time);
    if (kind == KEY_BASIC) {
        unsigned header[] = {time[0], time[1], 0, bytes};
        return key_result(out, capacity, needed, header, sizeof header, leaf, bytes);
    }
    if (kind == KEY_NODE) {
        unsigned header[] = {time[0], time[1], 0, 24 + bytes, 0, bytes};
        return key_result(out, capacity, needed, header, sizeof header, leaf, bytes);
    }
    if (kind == KEY_FULL) return key_result(out, capacity, needed, &full, sizeof full, NULL, 0);
    unsigned header[] = {time[0], time[1], 0, full.subkeys, full.longest_key, full.values, full.longest_value,
                         full.largest_size, bytes};
    return key_result(out, capacity, needed, header, sizeof header, leaf, bytes);
}

// The time of the last change takes a look at every value of the key found.
static unsigned enumerate_key(Handle h, unsigned index, unsigned kind, void *out, unsigned capacity,
                              unsigned *needed, int timed) {
    if (!needed || (capacity && !out)) return NT_BAD_ARG;
    if (kind > KEY_FULL) return NT_BAD_CLASS;
    if (!handle_slot(h)) return NT_BAD_HANDLE;
    Key key;
    Selection pick;
    pick.directory = 1;
    pick.index = index;
    int err = select_name(h, &pick, &key);
    if (err) return key_status(err);
    unsigned bytes = 2 * pick.units;
    Handle child;
    FullKey full;
    if (timed || kind == KEY_FULL) {
        if (!(err = open_direct(h, pick.name, ACCESS_QUERY, 0, &child, NULL))) {
            err = lookup(child, &key);
            close_key(child);
            if (!err) err = full_key(&key, &full);
        }
        // Whoever may not read the key still gets its name.
        if (err && kind == KEY_FULL) return key_status(err);
        if (!err) later(pick.written, full.written);
    }
    if (kind == KEY_BASIC) {
        unsigned header[] = {pick.written[0], pick.written[1], 0, bytes};
        return key_result(out, capacity, needed, header, sizeof header, pick.name, bytes);
    }
    if (kind == KEY_NODE) {
        unsigned header[] = {pick.written[0], pick.written[1], 0, 24 + bytes, 0, bytes};
        return key_result(out, capacity, needed, header, sizeof header, pick.name, bytes);
    }
    copy(full.written, pick.written, sizeof full.written);
    return key_result(out, capacity, needed, &full, sizeof full, NULL, 0);
}
unsigned NT_API(NtEnumerateKey, 24) NtEnumerateKey(Handle h, unsigned index, unsigned kind, void *out,
                                                   unsigned capacity, unsigned *needed) {
    return enumerate_key(h, index, kind, out, capacity, needed, 1);
}

enum { VALUE_BASIC, VALUE_FULL, VALUE_PARTIAL, VALUE_FULL_64, VALUE_PARTIAL_64 };
static unsigned value_result(const Key *key, const Unit *name, unsigned units, unsigned kind, void *out,
                             unsigned capacity, unsigned *needed) {
    unsigned header[5] = {0}, size = kind == VALUE_PARTIAL_64 ? 8 : kind == VALUE_FULL || kind == VALUE_FULL_64 ? 20 : 12;
    unsigned names = kind == VALUE_PARTIAL || kind == VALUE_PARTIAL_64 ? 0 : 2 * units, type = 0;
    unsigned offset = kind == VALUE_FULL || kind == VALUE_FULL_64 ? (size + names + 7) & ~7u : size + names;
    unsigned bytes = kind != VALUE_BASIC && capacity >= offset ? capacity - offset : 0;
    int err = query_key(key, name, &type, kind != VALUE_BASIC && capacity >= offset ? (uint8_t *)out + offset : NULL,
                        &bytes);
    if (err && err != MORE) return key_status(err);
    if (kind == VALUE_BASIC) bytes = 0;
    *needed = offset + bytes;
    if (capacity < size) return NT_TOO_SMALL;
    if (kind == VALUE_PARTIAL_64) {
        header[0] = type;
        header[1] = bytes;
    } else {
        header[1] = type;
        header[2] = kind == VALUE_PARTIAL ? bytes : kind == VALUE_BASIC ? names : offset;
        header[3] = bytes;
        header[4] = names;
    }
    copy(out, header, size);
    // The name is there whenever it fits, also if the data is not.
    if (names && capacity >= size + names) copy((uint8_t *)out + size, name, names);
    return capacity < *needed ? NT_OVERFLOW : 0;
}

unsigned NT_API(NtQueryValueKey, 24) NtQueryValueKey(Handle h, const NtKeyString *name,
        unsigned kind, void *out, unsigned capacity, unsigned *needed) {
    Unit label[MAX_PATH_UNITS];
    if (!needed || (capacity && !out)) return NT_BAD_ARG;
    unsigned uid, status = key_name(label, name);
    if (status) return status;
    if (kind > VALUE_PARTIAL_64) return NT_BAD_CLASS;
    Key key;
    if (!handle_slot(h) || lookup(h, &key)) return NT_BAD_HANDLE;
    if (!key_caller(&uid)) return NT_DENIED;
    return value_result(&key, label, name->length / 2, kind, out, capacity, needed);
}
unsigned NT_API(NtEnumerateValueKey, 24) NtEnumerateValueKey(Handle h, unsigned index, unsigned kind, void *out,
                                                             unsigned capacity, unsigned *needed) {
    if (!needed || (capacity && !out)) return NT_BAD_ARG;
    if (kind > VALUE_PARTIAL_64) return NT_BAD_CLASS;
    if (!handle_slot(h)) return NT_BAD_HANDLE;
    Key key;
    Selection pick;
    pick.directory = 0;
    pick.index = index;
    int err = select_name(h, &pick, &key);
    return err ? key_status(err) : value_result(&key, pick.name, pick.units, kind, out, capacity, needed);
}

typedef struct {
    const NtKeyString *name;
    unsigned bytes, offset, type;
} NtValueEntry;
unsigned NT_API(NtQueryMultipleValueKey, 24) NtQueryMultipleValueKey(Handle h, NtValueEntry *entries, unsigned count,
                                                                     void *out, unsigned *capacity, unsigned *needed) {
    if (!entries || !capacity) return NT_BAD_ARG;
    Key key;
    if (!handle_slot(h) || lookup(h, &key)) return NT_BAD_HANDLE;
    unsigned at = 0, status = 0;
    for (unsigned i = 0; i < count; ++i) {
        Unit label[MAX_PATH_UNITS];
        unsigned error = key_name(label, entries[i].name);
        if (error) return error;
        at = (at + 7) & ~7u;
        unsigned room = at < *capacity ? *capacity - at : 0;
        entries[i].bytes = room;
        entries[i].offset = at;
        int err = query_key(&key, label, &entries[i].type, room ? (uint8_t *)out + at : NULL, &entries[i].bytes);
        if (err && err != MORE) return key_status(err);
        if (entries[i].bytes > room) status = NT_OVERFLOW;
        at += entries[i].bytes;
    }
    if (needed) *needed = at;
    if (!status) *capacity = at;
    return status;
}

unsigned NT_API(NtSetValueKey, 24) NtSetValueKey(Handle h, const NtKeyString *name,
        unsigned title, unsigned kind, const void *data, unsigned bytes) {
    Unit label[MAX_PATH_UNITS];
    if (title) return NT_BAD_ARG;
    unsigned uid, status = key_name(label, name);
    if (status) return status;
    Key key;
    if (!handle_slot(h) || lookup(h, &key)) return NT_BAD_HANDLE;
    if (!key_caller(&uid)) return NT_DENIED;
    return key_status(set_key(&key, label, kind, data, bytes));
}
unsigned NT_API(NtDeleteValueKey, 8) NtDeleteValueKey(Handle h, const NtKeyString *name) {
    Unit label[MAX_PATH_UNITS];
    unsigned uid, status = key_name(label, name);
    if (status) return status;
    Key key;
    if (!handle_slot(h) || lookup(h, &key)) return NT_BAD_HANDLE;
    if (!key_caller(&uid)) return NT_DENIED;
    return key_status(delete_value(&key, label));
}

unsigned NT_API(NtDeleteKey, 4) NtDeleteKey(Handle h) {
    Key key;
    unsigned uid;
    if (!handle_slot(h) || lookup(h, &key)) return NT_BAD_HANDLE;
    if (!(key.access & 0x10000) || !key_caller(&uid) || (key.root != USER && !administrator(uid))) return NT_DENIED;
    unsigned i = ROOT_UNITS + 1;
    while (key.path[i] && key.path[i] != '\\') ++i;
    if (key.system || key.package || !key.path[i]) return NT_DENIED; // A hive stays.
    key.access |= ACCESS_SET;
    return key_status(remove_contents(&key, 0, 0, 1));
}
unsigned NT_API(NtFlushKey, 4) NtFlushKey(Handle h) {
    Key key;
    if (!handle_slot(h) || lookup(h, &key)) return NT_BAD_HANDLE;
    return key_status(flush_key(&key));
}
unsigned NT_API(NtRenameKey, 8) NtRenameKey(Handle h, const NtKeyString *name) {
    Unit label[MAX_PATH_UNITS];
    unsigned uid, status = key_name(label, name);
    if (status) return status;
    if (!handle_slot(h)) return NT_BAD_HANDLE;
    if (!key_caller(&uid)) return NT_DENIED;
    return key_status(rename_key(h, label));
}
static int tag_key(Handle h, unsigned tags) {
    KeySlot *slot = handle_slot(h);
    unsigned expected = (unsigned)h;
    while (slot && !__atomic_compare_exchange_n(&slot->id, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {
        if (expected != 1) return INVALID_HANDLE;
        expected = (unsigned)h;
        __asm__ volatile("pause");
    }
    if (!slot) return INVALID_HANDLE;
    slot->key.tags = tags;
    __atomic_store_n(&slot->id, (unsigned)h, __ATOMIC_RELEASE);
    return 0;
}
unsigned NT_API(NtSetInformationKey, 16) NtSetInformationKey(Handle h, unsigned kind, const void *data, unsigned bytes) {
    if (kind != 5) return kind > 6 ? NT_BAD_CLASS : NT_UNSUPPORTED; // KeySetHandleTagsInformation
    if (!data || bytes != 4) return 0xc0000004;
    unsigned tags;
    copy(&tags, data, 4);
    return key_status(tag_key(h, tags));
}

unsigned NT_API(NtNotifyChangeMultipleKeys, 48)
    NtNotifyChangeMultipleKeys(Handle h, unsigned count, const NtKeyAttributes *others, Handle event, void *apc,
                               void *context, uintptr_t io[2], unsigned filter, uint8_t subtree, void *data,
                               unsigned bytes, uint8_t async) {
    (void)context;
    // No caller gets a list of what changed, on Windows neither.
    if (count || others || apc || data || bytes) return NT_UNSUPPORTED;
    if (!handle_slot(h)) return NT_BAD_HANDLE;
    long err = watch_key(h, subtree, filter, event, async);
    unsigned status = err ? key_status(err) : async ? NT_PENDING : 0;
    if (io) io[0] = status;
    return status;
}
unsigned NT_API(NtNotifyChangeKey, 40)
    NtNotifyChangeKey(Handle h, Handle event, void *apc, void *context, uintptr_t io[2], unsigned filter,
                      uint8_t subtree, void *data, unsigned bytes, uint8_t async) {
    return NtNotifyChangeMultipleKeys(h, 0, NULL, event, apc, context, io, filter, subtree, data, bytes, async);
}

#ifndef _M_IX86
void wxe_check_handle(Handle); // dispatcher.c
#endif
unsigned NT_API(NtClose, 4) NtClose(Handle h) {
    if (h >= BASE && h < BASE + 0x1000000) return key_status(close_key(h));
#ifdef _M_IX86
    return CloseHandle(h) ? 0 : NT_BAD_HANDLE;
#else
    if ((h & ~0xffffffull) == TRANSACTION_KEY) return key_status(transaction_close_key(h));
    if ((h & ~DISPATCH_ID_MASK) == DISPATCH_KEYED)
        return close_keyed_event(h) ? 0 : NT_BAD_HANDLE;
    if ((h & ~DISPATCH_ID_MASK) == DISPATCH_AFD)
        return close_afd(h) ? 0 : NT_BAD_HANDLE;
    unsigned status = WxeNtClose(h);
    if (status == NT_BAD_HANDLE) {
        SetLastError(INVALID_HANDLE);
        wxe_check_handle(h);
    }
    return status;
#endif
}
