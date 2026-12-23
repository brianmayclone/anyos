// SPDX-License-Identifier: MIT
// Advapi32 on top of the native registry in nt_registry.h.

// A predefined key stands for the hive behind it.
static long enter(Handle h, unsigned need, Handle *real) {
    *real = h;
    return root_id(h) ? open_key(h, NULL, need, 0, real, NULL) : 0;
}
static void leave(Handle h, Handle real) {
    if (real != h) RegCloseKey(real);
}

static int value_label(NtKeyString *label, const Unit *name) {
    unsigned n = 0;
    while (name && name[n])
        if (++n >= 0x7fff) return TOO_LONG;
    label->length = (uint16_t)(2 * n);
    label->capacity = (uint16_t)(2 * n + 2);
    label->buffer = name ? name : L"";
    return 0;
}

long API(RegFlushKey, 4) RegFlushKey(Handle h) {
#ifndef _M_IX86
    if ((h & ~0xffffffull) == TRANSACTION_KEY) return 0; // Nothing is visible before the commit.
#endif
    Handle real;
    long err = enter(h, 0, &real);
    if (err) return err;
    err = key_error(NtFlushKey(real));
    leave(h, real);
    return err;
}

long API(RegSetValueExW, 24) RegSetValueExW(Handle h, const Unit *name, unsigned reserved, unsigned kind,
                                            const void *data, unsigned n) {
    if (reserved || n > LIMIT || (n && !data)) return INVALID;
#ifndef _M_IX86
    if ((h & ~0xffffffull) == TRANSACTION_KEY) return transaction_set(h, name, kind, data, n);
#endif
    NtKeyString label;
    Handle real;
    long err = value_label(&label, name);
    if (err || (err = enter(h, ACCESS_SET, &real))) return err;
    err = key_error(NtSetValueKey(real, &label, 0, kind, data, n));
    leave(h, real);
    return err;
}
long API(RegDeleteValueW, 8) RegDeleteValueW(Handle h, const Unit *name) {
    NtKeyString label;
    Handle real;
    long err = value_label(&label, name);
    if (err || (err = enter(h, ACCESS_SET, &real))) return err;
    err = key_error(NtDeleteValueKey(real, &label));
    leave(h, real);
    return err;
}

// KEY_VALUE_PARTIAL_INFORMATION and what follows it
typedef struct {
    unsigned title, type, bytes;
    uint8_t data[];
} ValueInfo;

long API(RegQueryValueExW, 24) RegQueryValueExW(Handle h, const Unit *name, unsigned *reserved,
                                                unsigned *type, void *data, unsigned *bytes) {
    if (reserved || (data && !bytes)) return INVALID;
#ifndef _M_IX86
    if ((h & ~0xffffffull) == TRANSACTION_KEY) return transaction_query(h, name, type, data, bytes);
#endif
    NtKeyString label;
    Handle real;
    long err = value_label(&label, name);
    if (err || (err = enter(h, ACCESS_QUERY, &real))) return err;
    unsigned local[128], cap = data ? *bytes : 0, needed;
    if (cap > LIMIT) cap = LIMIT;
    unsigned size = sizeof(ValueInfo) + cap;
    ValueInfo *info = size <= sizeof local ? (ValueInfo *)local : HeapAlloc(GetProcessHeap(), 0, size);
    if (!info) {
        err = 8;
    } else {
        unsigned status = NtQueryValueKey(real, &label, VALUE_PARTIAL, info, size, &needed);
        err = status == NT_OVERFLOW ? 0 : key_error(status);
        if (!err) {
            if (type) *type = info->type;
            if (bytes) *bytes = info->bytes;
            if (data && cap < info->bytes) err = MORE;
            else if (data) copy(data, info->data, info->bytes);
        }
        if ((void *)info != local) HeapFree(GetProcessHeap(), 0, info);
    }
    leave(h, real);
    return err;
}

// Filter and copy from one query, even if another process replaces the value.
static long get_value(Handle h, const Unit *name, unsigned flags, unsigned *type, void *data, unsigned *bytes) {
    NtKeyString label;
    Handle real;
    long err = value_label(&label, name);
    if (err || (err = enter(h, ACCESS_QUERY, &real))) return err;
    unsigned local[128], size = sizeof local - 4, needed = 0;
    ValueInfo *info = (ValueInfo *)local;
    for (;;) {
        unsigned status = NtQueryValueKey(real, &label, VALUE_PARTIAL, info, size, &needed);
        err = key_error(status);
        if (status != NT_OVERFLOW || needed > LIMIT + sizeof *info) break;
        if ((void *)info != local) HeapFree(GetProcessHeap(), 0, info);
        // Two units more, for missing terminators.
        size = needed;
        if (!(info = HeapAlloc(GetProcessHeap(), 0, size + 4))) {
            err = 8;
            break;
        }
    }
    leave(h, real);
    if (!err) {
        unsigned kind = info->type, cap = data ? *bytes : 0;
        int expand = kind == 2 && !(flags & 0x10000000); // RRF_NOEXPAND
        if (expand) kind = 1; // REG_EXPAND_SZ becomes REG_SZ
        if (!(err = value_filter(kind, flags))) {
            if (type) *type = kind;
            if (kind == 1 || kind == 2 || kind == 7) {
                err = get_string((Unit *)info->data, kind, info->bytes, expand, data, bytes);
            } else {
                if (bytes) *bytes = info->bytes;
                if (data && cap < info->bytes) err = MORE;
                else if (data) copy(data, info->data, info->bytes);
            }
        }
    }
    if (info && (void *)info != local) HeapFree(GetProcessHeap(), 0, info);
    return err;
}
long API(RegGetValueW, 28) RegGetValueW(Handle h, const Unit *path, const Unit *name, unsigned flags,
                                        unsigned *type, void *data, unsigned *bytes) {
    unsigned cap = (data && bytes) ? *bytes : 0;
    Handle opened = 0;
    long err = 0;
    if ((data && !bytes) || (flags & ~0x3003ffffu) || (flags & 0x30000) == 0x30000) err = INVALID;
    if (!err && path && *path) {
        err = open_key(h, path, ACCESS_QUERY | ((flags >> 8) & 0x300), 0, &opened, NULL);
        h = opened;
    }
    if (!err) err = get_value(h, name, flags, type, data, bytes);
    if (opened) RegCloseKey(opened);
    if (err && (flags & 0x20000000))
        for (unsigned i = 0; i < cap; i++) ((uint8_t *)data)[i] = 0;
    return err;
}

long API(RegQueryInfoKeyW, 48)
    RegQueryInfoKeyW(Handle h, Unit *cls, unsigned *class_units, unsigned *reserved,
                     unsigned *subkeys, unsigned *max_key, unsigned *max_class, unsigned *values,
                     unsigned *max_name, unsigned *max_size, unsigned *security, unsigned *last_write) {
    if (reserved || (cls && !class_units)) return INVALID;
    Handle real;
    long err = enter(h, ACCESS_QUERY, &real);
    if (err) return err;
    // Only the full information needs to list the key.
    int count = subkeys || max_key || values || max_name || max_size;
    unsigned needed;
    FullKey full = {0};
    unsigned status = NtQueryKey(real, count ? KEY_FULL : KEY_BASIC, &full, count ? sizeof full : 16, &needed);
    leave(h, real);
    if (status && (count || status != NT_OVERFLOW)) return key_error(status);
    // NtCreateKey only accepts keys without a class.
    int short_class = cls && !*class_units;
    if (class_units) *class_units = 0;
    if (cls && !short_class) *cls = 0;
    if (subkeys) *subkeys = full.subkeys;
    if (max_key) *max_key = full.longest_key / 2;
    if (max_class) *max_class = 0;
    if (values) *values = full.values;
    if (max_name) *max_name = full.longest_value / 2;
    if (max_size) *max_size = full.largest_size;
    // As for a handle without READ_CONTROL: there is no descriptor to read.
    if (security) *security = 0;
    if (last_write) copy(last_write, full.written, 8);
    return short_class ? MORE : 0;
}

// A list is read entry by entry. Keep one open handle for each predefined
// key while that goes on, or each entry would start another list.
static Handle listed[2][7];
static long enter_list(Handle h, int directory, unsigned index, Handle *real) {
    *real = h;
    unsigned root = root_id(h);
    if (!root) return 0;
    Handle *slot = &listed[directory][root & 15];
    if (index && (*real = __atomic_load_n(slot, __ATOMIC_ACQUIRE)) && !lookup(*real, &(Key){0})) return 0;
    long err = open_key(h, NULL, directory ? ACCESS_ENUMERATE : ACCESS_QUERY, 0, real, NULL);
    if (err) return err;
    Handle old = __atomic_exchange_n(slot, *real, __ATOMIC_ACQ_REL);
    if (old) RegCloseKey(old);
    return 0;
}

long API(RegEnumValueW, 32)
    RegEnumValueW(Handle h, unsigned index, Unit *name, unsigned *units, unsigned *reserved,
                  unsigned *type, void *data, unsigned *bytes) {
    if (!name || !units || reserved || (data && !bytes)) return INVALID;
    typedef struct {
        unsigned title, type, offset, bytes, name_bytes;
        Unit name[];
    } EnumInfo;
    Handle real;
    long err = enter_list(h, 0, index, &real);
    if (err) return err;
    unsigned local[256], cap = data ? *bytes : 0, needed = 0, size = sizeof local;
    EnumInfo *info = (EnumInfo *)local;
    for (;;) {
        unsigned status = NtEnumerateValueKey(real, index, VALUE_FULL, info, size, &needed);
        err = key_error(status);
        if (status != NT_OVERFLOW) break;
        unsigned want = data && info->bytes <= cap ? needed : info->offset;
        if (want <= size) { // The name is there, and nobody takes the data.
            err = 0;
            break;
        }
        if (needed > LIMIT + 0x10000) break;
        if ((void *)info != local) HeapFree(GetProcessHeap(), 0, info);
        size = needed;
        if (!(info = HeapAlloc(GetProcessHeap(), 0, size))) return 8;
    }
    if (!err) {
        unsigned n = info->name_bytes / 2;
        if (*units <= n) {
            err = MORE;
        } else {
            *units = n;
            copy(name, info->name, 2 * n);
            name[n] = 0;
            if (type) *type = info->type;
            if (bytes) *bytes = info->bytes;
            if (data && cap < info->bytes) err = MORE;
            else if (data) copy(data, (uint8_t *)info + info->offset, info->bytes);
        }
    }
    if ((void *)info != local) HeapFree(GetProcessHeap(), 0, info);
    return err;
}

long API(RegEnumKeyExW, 32)
    RegEnumKeyExW(Handle h, unsigned index, Unit *name, unsigned *units, unsigned *reserved,
                  Unit *cls, unsigned *class_units, unsigned *last_write) {
    if (!name || !units || reserved || (cls && !class_units)) return INVALID;
    Handle real;
    long err = enter_list(h, 1, index, &real);
    if (err) return err;
    struct {
        unsigned written[2], title, bytes;
        Unit name[260];
    } info;
    unsigned needed;
    if ((err = key_error(NtEnumerateKey(real, index, KEY_BASIC, &info, sizeof info, &needed)))) return err;
    unsigned n = info.bytes / 2;
    if (*units <= n) return MORE;
    *units = n;
    int short_class = cls && !*class_units;
    if (class_units) *class_units = 0;
    if (short_class) return MORE;
    if (last_write) copy(last_write, info.written, 8);
    if (cls) *cls = 0;
    copy(name, info.name, 2 * n);
    name[n] = 0;
    return 0;
}

#ifndef _M_IX86
long API(RegNotifyChangeKeyValue, 20)
    RegNotifyChangeKeyValue(Handle h, int subtree, unsigned filter, Handle event, int async) {
    // Closing a handle ends its notifications. Those of a predefined key stay.
    static Handle watched[7];
    if (root_id(h)) {
        Handle *slot = &watched[root_id(h) & 15], none = 0;
        if (!__atomic_load_n(slot, __ATOMIC_ACQUIRE)) {
            Handle fresh;
            long err = open_key(h, NULL, ACCESS_NOTIFY, 0, &fresh, NULL);
            if (err) return err;
            if (!__atomic_compare_exchange_n(slot, &none, fresh, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
                RegCloseKey(fresh);
        }
        h = __atomic_load_n(slot, __ATOMIC_ACQUIRE);
    }
    unsigned status = NtNotifyChangeKey(h, event, NULL, NULL, NULL, filter, (uint8_t)(subtree != 0), NULL, 0,
                                        (uint8_t)(async != 0));
    return status == NT_PENDING ? 0 : key_error(status);
}
#endif
