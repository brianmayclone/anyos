// SPDX-License-Identifier: MIT
// Process-local Win64 registry transactions. A commit can publish one
// existing key's value (the ordinary atomic file replacement) or create one
// empty leaf. Reject operations that would need a multi-file commit.
#define KTM_BASE 0x6000000000ull
enum { KTM_SLOTS = 32, KTM_INACTIVE = 6701, KTM_CONFLICT = 6800 };
typedef struct {
    unsigned busy, id, finished, opened, closed, create, staged, type, bytes;
    Key key;
    Unit value[MAX_PATH_UNITS];
    void *data;
} RegistryTransaction;

static RegistryTransaction transactions[KTM_SLOTS];

static void tx_release(RegistryTransaction *t) {
    __atomic_store_n(&t->busy, 0, __ATOMIC_RELEASE);
}

static int tx_acquire(Handle h, Handle tag, RegistryTransaction **out) {
    if ((h & ~0xffffffull) != tag) return INVALID_HANDLE;
    RegistryTransaction *t = &transactions[h % KTM_SLOTS];
    if (__atomic_exchange_n(&t->busy, 1, __ATOMIC_ACQUIRE)) return 170; // ERROR_BUSY
    if (!t->id || t->id != (h & 0xffffff) ||
        (tag == TRANSACTION_KEY && (!t->opened || t->closed))) {
        tx_release(t);
        return INVALID_HANDLE;
    }
    *out = t;
    return 0;
}

__declspec(dllexport) Handle CreateTransaction(void *security, const void *unit_of_work,
    unsigned options, unsigned isolation, unsigned flags, unsigned timeout, const Unit *description) {
    (void)description;
    if (security || unit_of_work || options || isolation || flags || timeout) {
        SetLastError(UNSUPPORTED);
        return (Handle)-1;
    }
    static unsigned generation;
    for (unsigned i = 0; i < KTM_SLOTS; i++) {
        RegistryTransaction *t = &transactions[i];
        if (__atomic_exchange_n(&t->busy, 1, __ATOMIC_ACQUIRE)) continue;
        if (t->id) {
            tx_release(t);
            continue;
        }
        unsigned gen = __atomic_add_fetch(&generation, 1, __ATOMIC_RELAXED) % 0x7ffff + 1;
        unsigned id = gen * KTM_SLOTS + i;
        t->finished = t->opened = t->closed = t->create = t->staged = 0;
        t->id = id;
        tx_release(t);
        return KTM_BASE | id;
    }
    SetLastError(8);
    return (Handle)-1;
}

int close_transaction(Handle h) {
    RegistryTransaction *t;
    int err = tx_acquire(h, KTM_BASE, &t);
    if (err) {
        SetLastError(err);
        return 0;
    }
    if (t->data) HeapFree(GetProcessHeap(), 0, t->data);
    t->data = NULL;
    t->id = 0;
    tx_release(t);
    return 1;
}

static long transaction_close_key(Handle h) {
    RegistryTransaction *t;
    int err = tx_acquire(h, TRANSACTION_KEY, &t);
    if (err) return err;
    t->closed = 1;
    tx_release(t);
    return 0;
}

static int tx_open(RegistryTransaction *t, Handle parent, const Unit *name, unsigned access,
                   Handle *out, unsigned *disposition) {
    if (t->finished) return KTM_INACTIVE;
    if (t->opened) return UNSUPPORTED;
    Key base;
    int err = lookup(parent, &base);
    if (err) return err;
    if (base.root != USER || base.package || base.temporary) return UNSUPPORTED;
    if (!(base.access & ACCESS_CREATE)) return DENIED;
    Handle opened;
    err = open_key(parent, name, access, 0, &opened, NULL);
    if (!err) {
        err = lookup(opened, &t->key);
        RegCloseKey(opened);
        if (err) return err;
        if (t->key.package || t->key.temporary) return UNSUPPORTED;
    } else {
        if (err != MISSING && err != PATH_NOT_FOUND) return err;
        // Only a leaf beneath an existing key can be created atomically.
        if (!*base.path || !name || !*name) return UNSUPPORTED;
        unsigned n = 0;
        while (base.path[n]) n++;
        if ((err = component(base.path, &n, &name, 0))) return err;
        if (*name) return UNSUPPORTED;
        base.access = access;
        t->key = base;
        t->create = 1;
    }
    t->opened = 1;
    if (disposition) *disposition = t->create ? 1 : 2;
    *out = TRANSACTION_KEY | t->id;
    return 0;
}

__declspec(dllexport) long RegCreateKeyTransactedW(Handle parent, const Unit *name,
    unsigned reserved, Unit *cls, unsigned options, unsigned access, void *security,
    Handle *out, unsigned *disp, Handle transaction, void *extended) {
    if (!out || reserved) return INVALID;
    *out = 0;
    if (extended || options || security || (cls && *cls)) return UNSUPPORTED;
    RegistryTransaction *t;
    int err = tx_acquire(transaction, KTM_BASE, &t);
    if (err) return err;
    err = tx_open(t, parent, name, access, out, disp);
    tx_release(t);
    return err;
}

static long transaction_set(Handle h, const Unit *name, unsigned type, const void *src, unsigned n) {
    RegistryTransaction *t;
    int err = tx_acquire(h, TRANSACTION_KEY, &t);
    if (err) return err;
    if (!name) name = L"";
    Key target = t->key;
    if (t->finished) err = KTM_INACTIVE;
    else if (t->create || (t->staged && !equal(t->value, name))) err = UNSUPPORTED;
    else if (!(err = value_path(&target, name, ACCESS_SET))) {
        void *data = HeapAlloc(GetProcessHeap(), 0, n ? n : 1);
        if (!data) err = 8;
        else {
            if (n) copy(data, src, n);
            if (t->data) HeapFree(GetProcessHeap(), 0, t->data);
            t->data = data;
            t->bytes = n;
            t->type = type;
            unsigned i = 0;
            while (i + 1 < MAX_PATH_UNITS && name[i]) {
                t->value[i] = name[i];
                i++;
            }
            t->value[i] = 0;
            t->staged = 1;
        }
    }
    tx_release(t);
    return err;
}

static long transaction_query(Handle h, const Unit *name, unsigned *type, void *data, unsigned *bytes) {
    RegistryTransaction *t;
    int err = tx_acquire(h, TRANSACTION_KEY, &t);
    if (err) return err;
    if (t->finished) err = KTM_INACTIVE;
    else if (!(t->key.access & ACCESS_QUERY)) err = DENIED;
    else if (t->create) err = MISSING;
    else if (t->staged && equal(t->value, name ? name : L"")) {
        if (type) *type = t->type;
        if (data && *bytes < t->bytes) err = MORE;
        else if (data && t->bytes) copy(data, t->data, t->bytes);
        if (bytes) *bytes = t->bytes;
    } else {
        Handle key;
        if (!(err = publish(&t->key, &key))) {
            err = query_value(key, name, type, data, bytes, 0, 0);
            RegCloseKey(key);
        }
    }
    tx_release(t);
    return err;
}

static int tx_finish(Handle transaction, int commit) {
    RegistryTransaction *t;
    int err = tx_acquire(transaction, KTM_BASE, &t);
    if (!err) {
        if (t->finished) err = KTM_INACTIVE;
        else if (commit && t->create) {
            if (!CreateDirectoryW(t->key.path, NULL)) {
                err = GetLastError();
                if (err == 183 || !err) err = KTM_CONFLICT;
            } else signal_watches(0, 0, t->key.path, 1);
        } else if (commit && t->staged) {
            Handle key;
            if (!(err = publish(&t->key, &key))) {
                err = RegSetValueExW(key, t->value, 0, t->type, t->data, t->bytes);
                RegCloseKey(key);
            }
        }
        if (!err) t->finished = 1;
        tx_release(t);
    }
    if (err) SetLastError(err);
    return !err;
}

__declspec(dllexport) int CommitTransaction(Handle transaction) { return tx_finish(transaction, 1); }
__declspec(dllexport) int RollbackTransaction(Handle transaction) { return tx_finish(transaction, 0); }
