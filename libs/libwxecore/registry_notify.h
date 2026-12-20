// SPDX-License-Identifier: MIT
// One-shot async notifications for changes made through this PE's registry.
// Keep a duplicate of the event so closing or reusing its public handle
// cannot signal an unrelated object. Never signal while holding the list lock.
OS int DuplicateHandle(Handle, Handle, Handle, Handle *, unsigned, int, unsigned);
OS int SetEvent(Handle);
OS unsigned GetCurrentThreadId(void);
OS unsigned FlsAlloc(void (*)(void *));
OS int FlsSetValue(unsigned, void *);
typedef struct Watch {
    struct Watch *next;
    Handle key, event;
    unsigned filter, thread;
    int subtree;
    Unit path[MAX_PATH_UNITS];
} Watch;
static Watch *watches;
static unsigned watch_lock, watch_count, watch_fls = UINT32_MAX;
static void lock_watches(void) {
    while (__atomic_exchange_n(&watch_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock_watches(void) {
    __atomic_store_n(&watch_lock, 0, __ATOMIC_RELEASE);
}

// File paths encode each component as K..., T... or V... . A volatile
// child's parent can be persistent, so compare after the storage prefix.
static int watches_change(Watch *w, const Unit *path, unsigned change) {
    if (!(w->filter & change)) return 0;
    unsigned i = ROOT_UNITS;
    while (w->path[i] && w->path[i] == path[i]) ++i;
    if (w->path[i] || path[i] != '\\') return 0;
    if (!w->subtree)
        while (path[++i])
            if (path[i] == '\\') return 0;
    return 1;
}
static void signal_watches(Handle closed, unsigned thread, const Unit *path, unsigned change) {
    if (!__atomic_load_n(&watch_count, __ATOMIC_ACQUIRE)) return;
    Watch *ready = NULL;
    lock_watches();
    for (Watch **link = &watches; *link;) {
        Watch *w = *link;
        if ((closed && w->key == closed) || (thread && w->thread == thread) ||
            (path && watches_change(w, path, change))) {
            *link = w->next;
            w->next = ready;
            ready = w;
            __atomic_sub_fetch(&watch_count, 1, __ATOMIC_RELAXED);
        } else {
            link = &w->next;
        }
    }
    unlock_watches();
    while (ready) {
        Watch *w = ready;
        ready = w->next;
        SetEvent(w->event);
        CloseHandle(w->event);
        HeapFree(GetProcessHeap(), 0, w);
    }
}
static void end_registry_thread(void *thread) {
    signal_watches(0, (uintptr_t)thread, NULL, 0);
}
long API(RegNotifyChangeKeyValue, 20)
    RegNotifyChangeKeyValue(Handle h, int subtree, unsigned filter, Handle event, int async) {
    if ((filter & ~0x1000000fu) || !(filter & 15)) return INVALID;
    if (!async || !(filter & 5)) return UNSUPPORTED;
    if (!event) return INVALID_HANDLE;
    Key key;
    int err = resolve(h, &key, ACCESS_NOTIFY);
    if (err || !(key.access & ACCESS_NOTIFY)) return err ? err : DENIED;
    Watch *w = HeapAlloc(GetProcessHeap(), 8, sizeof(*w));
    if (!w) return 8;
    w->key = h;
    w->filter = filter;
    w->subtree = subtree;
    copy(w->path, key.path, sizeof(w->path));
    if (!DuplicateHandle(UINTPTR_MAX, event, UINTPTR_MAX, &w->event, 0, 0, 2)) {
        HeapFree(GetProcessHeap(), 0, w);
        return INVALID_HANDLE;
    }
    lock_watches();
    // A close racing registration either invalidates this lookup or sees
    // the published entry before returning to its caller.
    if (!root_id(h)) err = lookup(h, &key);
    if (!err && __atomic_load_n(&watch_count, __ATOMIC_RELAXED) >= SLOTS) err = 8;
    if (!err && !(filter & 0x10000000)) {
        w->thread = GetCurrentThreadId();
        if (watch_fls == UINT32_MAX) watch_fls = FlsAlloc(end_registry_thread);
        if (watch_fls == UINT32_MAX || !FlsSetValue(watch_fls, (void *)(uintptr_t)w->thread))
            err = 8;
    }
    if (!err) {
        w->next = watches;
        watches = w;
        __atomic_add_fetch(&watch_count, 1, __ATOMIC_RELEASE);
    }
    unlock_watches();
    if (err) {
        CloseHandle(w->event);
        HeapFree(GetProcessHeap(), 0, w);
    }
    return err;
}
