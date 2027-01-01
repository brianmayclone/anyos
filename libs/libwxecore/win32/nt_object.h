// SPDX-License-Identifier: MIT
// ntdll functions for any kind of handle, and the transacted registry.
// Registry keys are handles of this module, all others belong to the kernel.
OS int DuplicateHandle(Handle, Handle, Handle, Handle *, unsigned, int, unsigned);
OS unsigned GetFileType(Handle);
OS unsigned GetFinalPathNameByHandleW(Handle, Unit *, unsigned, unsigned);
OS int SetEvent(Handle);
extern unsigned __stdcall QueryDosDeviceW(const Unit *, Unit *, unsigned);

#ifdef _WIN64
OS unsigned WxeObjectInfo(Handle, unsigned);
unsigned WxeProcessId(Handle);
#else
extern unsigned wxe_call(unsigned, unsigned, unsigned, unsigned, unsigned);
#define WxeObjectInfo(h, kind) wxe_call(0x311, h, kind, 0, 0)
#define WxeProcessId GetProcessId
OS unsigned GetProcessId(Handle);
#endif
OS unsigned GetProcessIdOfThread(Handle);

static int is_key(Handle h) { return h >= BASE && h < BASE + 0x1000000; }

unsigned NT_API(NtSetEvent, 8) NtSetEvent(Handle h, unsigned *previous) {
    if (previous) return NT_UNSUPPORTED; // The kernel does not report the old state.
    return SetEvent(h) ? 0 : key_status(GetLastError());
}

unsigned NT_API(NtDuplicateObject, 28) NtDuplicateObject(Handle from, Handle h, Handle to, Handle *out,
        unsigned access, unsigned attributes, unsigned options) {
    enum { CLOSE_SOURCE = 1, SAME_ACCESS = 2, INHERIT = 2, SELF = -1 };
    if (!is_key(h)) {
        if (DuplicateHandle(from, h, to, out, access, (attributes & INHERIT) != 0, options & 3)) return 0;
        return key_status(GetLastError());
    }
    // The table of open keys belongs to one process.
    if (from != (Handle)SELF || (to && to != (Handle)SELF)) return NT_UNSUPPORTED;
    Key key;
    if (lookup(h, &key)) return NT_BAD_HANDLE;
    unsigned status = 0;
    if (out) {
        *out = 0;
        if (options & SAME_ACCESS) {
            status = key_status(publish(&key, out));
        } else {
            static const NtKeyString self = {0, 0, L""};
            NtKeyAttributes a = {.length = sizeof a, .root = h, .name = &self, .flags = 0x40};
            status = nt_key_open(out, access, &a, 0, NULL, 0);
        }
    }
    if (options & CLOSE_SOURCE) close_key(h);
    return status;
}

// OBJECT_NAME_INFORMATION and the start of OBJECT_TYPE_INFORMATION: a
// UNICODE_STRING with its text behind the structure.
static unsigned text_result(void *out, unsigned capacity, unsigned *needed, unsigned size, const Unit *text) {
    unsigned n = 0;
    while (text[n]) ++n;
    unsigned bytes = n ? 2 * n + 2 : 0;
    if (needed) *needed = size + bytes;
    if (capacity < size + bytes) return 0xc0000004; // STATUS_INFO_LENGTH_MISMATCH
    volatile uint8_t *clear = out;
    for (unsigned i = 0; i < size; ++i) clear[i] = 0;
    NtKeyString *s = out;
    if (n) {
        s->length = (uint16_t)(2 * n);
        s->capacity = (uint16_t)bytes;
        s->buffer = (Unit *)((uint8_t *)out + size);
        copy((uint8_t *)out + size, text, bytes);
    }
    return 0;
}

// The caller borrows the handle. The kernel caches its slot under the
// process table lock so that a recycled handle cannot name another object.
unsigned NT_API(BaseGetNamedObjectDirectory, 4) BaseGetNamedObjectDirectory(Handle *out) {
    if (!out) return NT_BAD_ARG;
    *out = WxeObjectInfo(0, 8);
    return *out ? 0 : key_status(GetLastError());
}

static unsigned directory_name(Handle h, void *out, unsigned capacity, unsigned *needed) {
    unsigned code = WxeObjectInfo(h, 9);
    if (!code) return NT_BAD_HANDLE;
    static const Unit prefix[] = L"\\Sessions\\", suffix[] = L"\\BaseNamedObjects";
    Unit name[48], digits[10];
    unsigned n = 0, pos = 0, session = code - 1;
    if (session) {
        copy(name, prefix, sizeof prefix - 2);
        pos = sizeof prefix / 2 - 1;
        do { digits[n++] = '0' + session % 10; } while ((session /= 10));
        while (n) name[pos++] = digits[--n];
    }
    copy(name + pos, suffix, sizeof suffix);
    return text_result(out, capacity, needed, sizeof(NtKeyString), name);
}

unsigned NT_API(NtQueryObject, 20) NtQueryObject(Handle h, unsigned kind, void *out, unsigned capacity, unsigned *needed) {
    enum { OBJECT_BASIC, OBJECT_NAME, OBJECT_TYPE, TYPE_BYTES = sizeof(void *) == 8 ? 104 : 96 };
    if (kind > OBJECT_TYPE) return NT_BAD_CLASS;
    if (capacity && !out) return NT_BAD_ARG;
    Unit text[MAX_PATH_UNITS + 64];
    if (is_key(h)) {
        Key key;
        if (lookup(h, &key)) return NT_BAD_HANDLE;
        if (kind == OBJECT_TYPE) return text_result(out, capacity, needed, TYPE_BYTES, L"Key");
        unsigned n = full_name(&key, text);
        if (kind == OBJECT_NAME) return text_result(out, capacity, needed, sizeof(NtKeyString), text);
        unsigned info[14] = {[1] = key.access & 0xf003f, [2] = 1, [3] = 1, [9] = sizeof(NtKeyString) + 2 * n + 2,
                             [10] = TYPE_BYTES + 8};
        if (needed) *needed = sizeof info;
        if (capacity != sizeof info) return 0xc0000004;
        copy(out, info, sizeof info);
        return 0;
    }
    const Handle child = sizeof(void *) == 8 ? (Handle)0x5100000000 >> 24 : 0x51;
    static const Unit *const names[] = {
        L"Process", L"Thread", L"Section", L"Mutant", L"Semaphore", L"Event", L"File", L"Directory",
    };
    // Handles from CreateProcess belong to this module, odd ones are threads.
    unsigned type = 0;
    if (h >> 24 == child) type = GetProcessIdOfThread(h) ? 2 : WxeProcessId(h) ? 1 : 0;
    else type = WxeObjectInfo(h, 4);
    if (type && type <= sizeof names / sizeof *names) {
        if (kind == OBJECT_TYPE) return text_result(out, capacity, needed, TYPE_BYTES, names[type - 1]);
        unsigned access = h >> 24 == child ? 0x1fffff : WxeObjectInfo(h, 5);
        if (kind == OBJECT_BASIC && access) {
            unsigned handles = h >> 24 == child ? 1 : WxeObjectInfo(h, 6);
            unsigned info[14] = {[1] = access, [2] = handles, [3] = handles, [10] = TYPE_BYTES + 8};
            if (type == 7) info[10] = TYPE_BYTES + sizeof(L"File");
            if (type == 8) {
                unsigned length = 0;
                if (directory_name(h, 0, 0, &length) != 0xc0000004) return NT_BAD_HANDLE;
                info[9] = length;
                info[10] = TYPE_BYTES + sizeof(L"Directory");
            }
            if (needed) *needed = sizeof info;
            if (capacity != sizeof info) return 0xc0000004;
            copy(out, info, sizeof info);
            return 0;
        }
        if (type == 8 && kind == OBJECT_NAME) return directory_name(h, out, capacity, needed);
        if (type != 7) return NT_UNSUPPORTED;
    }
    enum { DISK = 1 };
    if (GetFileType(h) != DISK) {
        unsigned err = GetLastError();
        return err == INVALID_HANDLE ? NT_BAD_HANDLE : NT_UNSUPPORTED;
    }
    if (kind == OBJECT_TYPE) return text_result(out, capacity, needed, TYPE_BYTES, L"File");
    if (kind != OBJECT_NAME) return NT_UNSUPPORTED;
    // \\?\C:\Name is \Device\HarddiskVolumeN\Name.
    Unit path[MAX_PATH_UNITS];
    unsigned n = GetFinalPathNameByHandleW(h, path, MAX_PATH_UNITS, 0);
    if (!n || n >= MAX_PATH_UNITS) return n ? NT_NAME_TOO_LONG : key_status(GetLastError());
    if (n < 6 || path[5] != ':') return NT_UNSUPPORTED;
    const Unit drive[] = {path[4], ':', 0};
    if (!QueryDosDeviceW(drive, text, 64)) return key_status(GetLastError());
    unsigned at = 0;
    while (text[at]) ++at;
    copy(text + at, path + 6, 2 * (n - 5));
    return text_result(out, capacity, needed, sizeof(NtKeyString), text);
}

// WXE decides by the owner of a hive and has no security descriptors.
unsigned NT_API(NtQuerySecurityObject, 20) NtQuerySecurityObject(Handle h, unsigned info, void *out,
        unsigned capacity, unsigned *needed) {
    (void)info, (void)out, (void)capacity;
    if (needed) *needed = 0;
    return is_key(h) && lookup(h, &(Key){0}) ? NT_BAD_HANDLE : NT_UNSUPPORTED;
}
unsigned NT_API(NtSetSecurityObject, 12) NtSetSecurityObject(Handle h, unsigned info, const void *descriptor) {
    (void)info;
    if (!descriptor) return 0xc0000005;
    return is_key(h) && lookup(h, &(Key){0}) ? NT_BAD_HANDLE : NT_UNSUPPORTED;
}

#ifndef _M_IX86
static unsigned transacted_status(long err) {
    return err == KTM_INACTIVE ? 0xc0190003 : err == KTM_CONFLICT ? 0xc0190001 : key_status(err);
}
static unsigned open_transacted(Handle *out, unsigned access, const NtKeyAttributes *a, Handle transaction,
                                int create, unsigned *disposition) {
    if (!out || !a || a->length < sizeof *a || !a->name) return NT_BAD_ARG;
    *out = 0;
    Unit leaf[256];
    const NtKeyString *full = a->name;
    if ((full->length & 1) || full->length > full->capacity || (full->length && !full->buffer)) return NT_BAD_ARG;
    unsigned n = full->length / 2, at = n;
    while (at && full->buffer[at - 1] != '\\') --at;
    if (n - at > 255) return NT_NAME_TOO_LONG;
    copy(leaf, full->buffer + at, 2 * (n - at));
    leaf[n - at] = 0;
    // The parent must exist. A transaction creates one key at most.
    NtKeyString front = {(uint16_t)(at ? 2 * (at - 1) : 0), full->capacity, full->buffer};
    NtKeyAttributes parent = {.length = sizeof parent, .root = a->root, .name = &front, .flags = a->flags};
    Handle key;
    unsigned status = nt_key_open(&key, 0x2000000, &parent, 0, NULL, 0);
    if (status) return status;
    RegistryTransaction *t;
    int err = tx_acquire(transaction, KTM_BASE, &t);
    if (!err) {
        err = tx_open(t, key, leaf, access, out, disposition);
        if (!err && t->create && !create) {
            t->opened = t->create = 0;
            *out = 0;
            err = MISSING;
        }
        tx_release(t);
    }
    close_key(key);
    return transacted_status(err);
}
unsigned NT_API(NtOpenKeyTransactedEx, 20) NtOpenKeyTransactedEx(Handle *out, unsigned access,
        const NtKeyAttributes *a, unsigned options, Handle transaction) {
    if (options & ~12u) return NT_UNSUPPORTED;
    return open_transacted(out, access, a, transaction, 0, NULL);
}
unsigned NT_API(NtOpenKeyTransacted, 16) NtOpenKeyTransacted(Handle *out, unsigned access,
        const NtKeyAttributes *a, Handle transaction) {
    return open_transacted(out, access, a, transaction, 0, NULL);
}
unsigned NT_API(NtCreateKeyTransacted, 32) NtCreateKeyTransacted(Handle *out, unsigned access,
        const NtKeyAttributes *a, unsigned title, const NtKeyString *cls, unsigned options, Handle transaction,
        unsigned *disposition) {
    if (title || (cls && cls->length) || options) return NT_UNSUPPORTED;
    return open_transacted(out, access, a, transaction, 1, disposition);
}
#endif

// The last failure of this thread as a status. Win32 numbers keep their value
// in the form that RtlNtStatusToDosError turns back.
unsigned NT_API(RtlGetLastNtStatus, 0) RtlGetLastNtStatus(void) {
    unsigned code = GetLastError();
    return !code || (code & 0xe0000000u) ? code : 0xc0070000u | (code & 0xffff);
}
