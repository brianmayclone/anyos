// SPDX-License-Identifier: MIT
// Native Unicode key calls share the Win64 registry's handles, access checks,
// user namespace, value encoding and on-disk representation.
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
#include "dispatcher.h"
OS unsigned WxeNtClose(Handle);
extern int wxe_rpc_thread_identity(unsigned *);

static unsigned key_status(long err) {
    switch (err) {
    case 0: return 0;
    case MISSING: return 0xc0000034;
    case PATH_NOT_FOUND: return 0xc000003a;
    case INVALID: return 0xc000000d;
    case DENIED: return 0xc0000022;
    case INVALID_HANDLE: return 0xc0000008;
    case TOO_LONG: return 0xc0000106;
    case MORE: return 0x80000005;
    case UNSUPPORTED: return 0xc00000bb;
    case 8: return 0xc0000017;
    default: return 0xc0000001;
    }
}

static int key_name(Unit *out, const NtKeyString *name) {
    if (!name || (name->length & 1) || name->length > name->capacity ||
        (name->length && !name->buffer) || name->length / 2 >= MAX_PATH_UNITS)
        return 0;
    unsigned n = name->length / 2;
    for (unsigned i = 0; i < n; ++i) {
        if (!(out[i] = name->buffer[i])) return 0;
    }
    out[n] = 0;
    return 1;
}

// Do not interpret a foreign SID as HKCU or allow the process identity to
// stand in for another RPC caller.
static int key_caller(unsigned *uid) {
    unsigned me, caller;
    if (!WxeCurrentPrincipal(&me) || (wxe_rpc_thread_identity(&caller) && caller != me))
        return 0;
    *uid = me & 65535;
    return 1;
}

static int key_prefix(const Unit **path, const Unit *prefix) {
    const Unit *p = *path;
    while (*prefix)
        if (wxe_uppercase(*p++) != wxe_uppercase(*prefix++)) return 0;
    *path = p;
    return 1;
}

static unsigned nt_key_open(Handle *result, unsigned access, const NtKeyAttributes *attrs,
                            unsigned options, unsigned *disposition, int create) {
    if (!result) return 0xc000000d;
    *result = 0;
    Unit path[MAX_PATH_UNITS];
    if (!attrs || attrs->length != sizeof *attrs || !key_name(path, attrs->name))
        return 0xc000000d;
    if (attrs->security || attrs->qos || (attrs->flags & ~0x40u) || options > (unsigned)create ||
        (access & ~0x2031fu)) return 0xc00000bb;
    unsigned uid;
    if (!key_caller(&uid)) return 0xc0000022;
    Handle root = attrs->root;
    const Unit *name = path;
    if (root) {
        if (!handle_slot(root)) return 0xc0000008;
        if (*name == '\\') return 0xc0000033;
    } else {
        if (key_prefix(&name, L"\\Registry\\Machine")) {
            root = MACHINE;
        } else if (key_prefix(&name, L"\\Registry\\User\\S-1-22-1-")) {
            if (*name < '0' || *name > '9') return 0xc0000033;
            unsigned id = 0;
            while (*name >= '0' && *name <= '9') {
                id = id * 10 + *name++ - '0';
                if (id > 65535) return 0xc0000022;
            }
            if (id != uid) return 0xc0000022;
            root = USER;
        } else return 0xc000003a;
        if (*name && *name++ != '\\') return 0xc000003a;
    }
    return key_status(create
        ? RegCreateKeyExW(root, name, 0, NULL, options, access, NULL, result, disposition)
        : RegOpenKeyExW(root, name, options, access, result));
}

unsigned API(NtCreateKey, 28) NtCreateKey(Handle *out, unsigned access, const NtKeyAttributes *a,
        unsigned title, const NtKeyString *cls, unsigned options, unsigned *disposition) {
    if (title || (cls && cls->length)) return 0xc00000bb;
    return nt_key_open(out, access, a, options, disposition, 1);
}
unsigned API(NtOpenKeyEx, 16) NtOpenKeyEx(Handle *out, unsigned access, const NtKeyAttributes *a,
        unsigned options) {
    return nt_key_open(out, access, a, options, NULL, 0);
}
unsigned API(NtOpenKey, 12) NtOpenKey(Handle *out, unsigned access, const NtKeyAttributes *a) {
    return NtOpenKeyEx(out, access, a, 0);
}

unsigned API(NtQueryValueKey, 24) NtQueryValueKey(Handle h, const NtKeyString *name,
        unsigned kind, void *out, unsigned capacity, unsigned *needed) {
    Unit label[MAX_PATH_UNITS];
    if (!needed || (capacity && !out) || !key_name(label, name)) return 0xc000000d;
    if (kind != 2) return 0xc0000003; // KeyValuePartialInformation only
    if (!handle_slot(h)) return 0xc0000008;
    unsigned uid;
    if (!key_caller(&uid)) return 0xc0000022;
    unsigned header[3] = {0, 0, 0};
    unsigned bytes = capacity >= sizeof header ? capacity - sizeof header : 0;
    void *payload = capacity >= sizeof header ? (uint8_t *)out + sizeof header : NULL;
    long err = RegQueryValueExW(h, label, NULL, header + 1, payload, &bytes);
    if (err && err != MORE) return key_status(err);
    *needed = sizeof header + bytes;
    if (capacity < sizeof header) return 0xc0000023;
    header[2] = bytes;
    copy(out, header, sizeof header);
    return key_status(err);
}

unsigned API(NtSetValueKey, 24) NtSetValueKey(Handle h, const NtKeyString *name,
        unsigned title, unsigned kind, const void *data, unsigned bytes) {
    Unit label[MAX_PATH_UNITS];
    if (title || !key_name(label, name)) return 0xc000000d;
    if (!handle_slot(h)) return 0xc0000008;
    unsigned uid;
    if (!key_caller(&uid)) return 0xc0000022;
    return key_status(RegSetValueExW(h, label, 0, kind, data, bytes));
}

unsigned API(NtDeleteKey, 4) NtDeleteKey(Handle h) {
    // The native open path grants no DELETE right. Do not silently remove
    // a key through an Advapi32 handle or claim it has been deleted.
    Key key;
    if (!handle_slot(h) || lookup(h, &key)) return 0xc0000008;
    return key.access & 0x10000 ? 0xc00000bb : 0xc0000022;
}

unsigned API(NtClose, 4) NtClose(Handle h) {
    if (h >= BASE && h < BASE + 0x1000000) return key_status(RegCloseKey(h));
    if ((h & ~DISPATCH_ID_MASK) == DISPATCH_KEYED)
        return close_keyed_event(h) ? 0 : 0xc0000008;
    if ((h & ~DISPATCH_ID_MASK) == DISPATCH_AFD)
        return close_afd(h) ? 0 : 0xc0000008;
    return WxeNtClose(h);
}
