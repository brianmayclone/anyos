// SPDX-License-Identifier: MIT
// Notifications about changes. The kernel knows the watches of all programs
// (kernel/src/syscall/windows/registry_watch.rs). A program that has changed
// something in the files of the registry tells it afterwards.
#ifdef _M_IX86
static unsigned registry_watch(unsigned op, uintptr_t a, unsigned b) { return wxe_call(0x335, op, a, b, 0); }
#else
OS unsigned WxeRegistryWatch(unsigned, uintptr_t, unsigned);
static unsigned registry_watch(unsigned op, uintptr_t a, unsigned b) { return WxeRegistryWatch(op, a, b); }
#endif
OS Handle CreateEventW(void *, int, int, const Unit *);
OS unsigned WaitForSingleObject(Handle, unsigned);
enum { WATCH_ADD = 1, WATCH_CHANGED, WATCH_CLOSED };
static int watching; // Whether a key of this program ever had a watch

static void tell_change(const Unit *path, unsigned change) {
    // Those who write should not lose their error to those who listen.
    unsigned error = GetLastError();
    registry_watch(WATCH_CHANGED, (uintptr_t)path, change);
    SetLastError(error);
}
static void end_watches(Handle closed) {
    if (__atomic_load_n(&watching, __ATOMIC_ACQUIRE)) registry_watch(WATCH_CLOSED, closed, 0);
}
static long watch_key(Handle h, int subtree, unsigned filter, Handle event, int async) {
    if ((filter & ~0x1000000fu) || !(filter & 15)) return INVALID;
    if (!(filter & 5)) return UNSUPPORTED;
    Key key;
    int err = lookup(h, &key);
    if (err || !(key.access & ACCESS_NOTIFY)) return err ? err : DENIED;
    if (async && !event) return INVALID_HANDLE;
    // A call that waits itself does not look at the event of the caller.
    if (!async && !(event = CreateEventW(NULL, 1, 0, NULL))) return GetLastError();
    struct {
        uint64_t key, event, path;
        unsigned filter, subtree;
    } watch = {h & ~(Handle)(STEP - 1), event, (uintptr_t)key.path, filter, subtree != 0};
    __atomic_store_n(&watching, 1, __ATOMIC_RELEASE);
    err = (int)registry_watch(WATCH_ADD, (uintptr_t)&watch, 0);
    // Another thread can have closed the key in between.
    if (!err && (err = lookup(h, &key))) end_watches((Handle)watch.key);
    if (!async) {
        if (!err) WaitForSingleObject(event, ~0u);
        CloseHandle(event);
    }
    return err;
}
