// SPDX-License-Identifier: MIT
// ReadDirectoryChangesW. Native anyOS has no recursive change queue, so
// bounded snapshots are compared while a request is pending: by whoever waits
// at the completion port, by the caller itself if the call blocks, and by one
// thread for the requests that end with an event or a routine.
DISPATCH_IMPORT uintptr_t __stdcall FindFirstFileW(const u16 *, void *);
DISPATCH_IMPORT int __stdcall FindNextFileW(uintptr_t, void *);
DISPATCH_IMPORT int __stdcall FindClose(uintptr_t);
DISPATCH_IMPORT int __stdcall GetFileAttributesExW(const u16 *, u32, void *);
#ifndef _M_IX86
DISPATCH_IMPORT u32 GetLastError(void);
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
DISPATCH_IMPORT u32 GetFileType(uintptr_t);
#endif

typedef struct {
    u32 attrs[9], reserved[2];
    u16 name[260], alternate[14];
} FindData;
_Static_assert(sizeof(FindData) == 592, "WIN32_FIND_DATAW");

typedef struct Entry {
    struct Entry *next;
    u32 attrs[9], length, hash, matched;
    u16 name[];
} Entry;
typedef struct {
    Entry *entries[128];
    u32 count;
} Snapshot;
typedef struct {
    uintptr_t file, port, key, *op;
    u32 *out, capacity, mask, checked, owner;
    int recursive;
    Snapshot *before;
    void *routine;
    u32 pause;    // Time between two looks, longer for a large folder
    int blocking; // The caller waits and looks itself
} Watch;
// What a folder looked like at the end of its last request. Changes until the
// next one belong to that, as long as the handle stays open.
typedef struct {
    uintptr_t file;
    u32 mask;
    int recursive;
    Snapshot *last;
} Kept;
enum { WATCHES = 32, PAUSE = 100, LONGEST_PAUSE = 5000 };
static Watch watches[WATCHES];
static Kept kept[WATCHES];
static u32 watch_lock, watch_count, kept_count, kept_next, watcher;
static void lock_watches(void) {
    while (__atomic_exchange_n(&watch_lock, 1, __ATOMIC_ACQUIRE))
        Sleep(1);
}
static void unlock_watches(void) { __atomic_store_n(&watch_lock, 0, __ATOMIC_RELEASE); }

static void discard(Snapshot *snap) {
    for (unsigned i = 0; i < 128; i++) {
        Entry *e = snap->entries[i];
        while (e) {
            Entry *next = e->next;
            packet_free(e);
            e = next;
        }
    }
    packet_free(snap);
}

static void forget(Kept *k) {
    if (!k->last) return;
    discard(k->last);
    k->last = NULL;
    --kept_count;
}
static void keep(const Watch *w, Snapshot *last) {
    Kept *k = NULL;
    for (unsigned i = 0; i < WATCHES; ++i)
        if (kept[i].last && kept[i].file == w->file) k = &kept[i];
    for (unsigned i = 0; !k && i < WATCHES; ++i)
        if (!kept[i].last) k = &kept[i];
    if (!k) k = &kept[kept_next++ % WATCHES];
    forget(k);
    *k = (Kept){w->file, w->mask, w->recursive, last};
    ++kept_count;
}
static Snapshot *take_kept(const Watch *w) {
    for (unsigned i = 0; i < WATCHES; ++i) {
        Kept *k = &kept[i];
        if (!k->last || k->file != w->file) continue;
        Snapshot *last = k->last;
        if (k->mask != w->mask || k->recursive != w->recursive) return forget(k), NULL;
        k->last = NULL;
        --kept_count;
        for (unsigned j = 0; j < 128; ++j)
            for (Entry *e = last->entries[j]; e; e = e->next) e->matched = 0;
        return last;
    }
    return NULL;
}

// Keep a single native path on the stack. Skip reparse points, and
// impose limits on depth, entries and names even for recursive watches.
static u32 scan(Watch *w, Snapshot *snap, u16 *path, u32 root, u32 pos, u32 depth) {
    if (depth > 24 || pos + 3 >= 512)
        return 206;
    path[pos] = '/';
    path[pos + 1] = '*';
    path[pos + 2] = 0;
    FindData data;
    uintptr_t h = FindFirstFileW(path, &data);
    if (h == UINTPTR_MAX) {
        u32 error = GetLastError();
        return error == 2 ? 0 : error;
    }
    u32 error = 0;
    do {
        if (data.name[0] == '.' && (!data.name[1] || (data.name[1] == '.' && !data.name[2])))
            continue;
        u32 n = pos + 1;
        for (u32 j = 0; data.name[j]; j++) {
            if (n >= 511) {
                error = 206;
                break;
            }
            path[n++] = data.name[j];
        }
        if (error || snap->count >= 4096) {
            if (!error) error = 8;
            break;
        }
        path[n] = 0;
        if ((w->mask & 0x50) && !GetFileAttributesExW(path, 0, data.attrs))
            continue; // Removed during enumeration.
        Entry *e = packet_alloc(sizeof *e + (n - root) * 2);
        if (!e) {
            error = 8;
            break;
        }
        e->hash = 0;
        e->length = n - root;
        e->matched = 0;
        for (u32 j = 0; j < e->length; j++) {
            u16 c = path[root + j];
            e->name[j] = c == '/' ? '\\' : c;
            e->hash = e->hash * 31 + e->name[j];
        }
        for (u32 j = 0; j < 9; j++)
            e->attrs[j] = data.attrs[j];
        Entry **bucket = &snap->entries[e->hash % 128];
        e->next = *bucket;
        *bucket = e;
        snap->count++;
        if (w->recursive && (e->attrs[0] & 0x410) == 16) {
            error = scan(w, snap, path, root, n, depth + 1);
            if (error)
                break;
        }
    } while (FindNextFileW(h, &data));
    if (!error && GetLastError() != 18)
        error = GetLastError();
    FindClose(h);
    return error;
}

static u32 snapshot(Watch *w, Snapshot **out) {
    u16 path[512];
    u32 error = WxeDescriptor(w->file, 5, U(path));
    if (error) return error;
    unsigned n = 0;
    while (path[n]) n++;
    Snapshot *snap = packet_alloc(sizeof *snap);
    if (!snap)
        return 8;
    __builtin_memset(snap, 0, sizeof *snap);
    error = scan(w, snap, path, n + 1, n, 0);
    if (error)
        discard(snap);
    else
        *out = snap;
    return error;
}

static int changed(Watch *w, Entry *a, Entry *b) {
    if ((w->mask & 4) && a->attrs[0] != b->attrs[0]) return 1;
    if ((w->mask & 8) && (a->attrs[7] != b->attrs[7] || a->attrs[8] != b->attrs[8])) return 1;
    if ((w->mask & 16) && (a->attrs[5] != b->attrs[5] || a->attrs[6] != b->attrs[6])) return 1;
    if ((w->mask & 64) && (a->attrs[1] != b->attrs[1] || a->attrs[2] != b->attrs[2])) return 1;
    return 0;
}

static u32 compare_snapshot(Watch *w, Snapshot *now) {
    u32 bytes = 0, *last = NULL;
    for (unsigned pass = 0; pass < 2; ++pass) {
        for (unsigned i = 0; i < 128; ++i) {
            Entry *e = (pass ? w->before : now)->entries[i];
            for (; e; e = e->next) {
                u32 action = pass ? 2 : 1;
                if (pass && e->matched)
                    continue;
                if (!pass) {
                    for (Entry *b = w->before->entries[i]; b; b = b->next) {
                        if (b->hash != e->hash || b->length != e->length)
                            continue;
                        u32 j = 0;
                        while (j < e->length && b->name[j] == e->name[j]) j++;
                        if (j != e->length)
                            continue;
                        b->matched = 1;
                        action = changed(w, b, e) ? 3 : 0;
                        break;
                    }
                }
                if (!action || (action != 3 && !(w->mask & ((e->attrs[0] & 16) ? 2 : 1))))
                    continue;
                u32 size = (12 + 2 * e->length + 3) & ~3u;
                if (size > w->capacity - bytes)
                    return UINT32_MAX; // Overflow reports zero bytes, requiring a rescan.
                last = w->out + bytes / 4;
                last[0] = size;
                last[1] = action;
                last[2] = e->length * 2;
                for (u32 j = 0; j < e->length; j++)
                    ((u16 *)(last + 3))[j] = e->name[j];
                bytes += size;
            }
        }
    }
    if (last)
        last[0] = 0;
    return bytes;
}

int wxe_queue_transfer(u32 thread, void *routine, u32 error, u32 bytes, void *ov);
// `now` stays for the next request, NULL if there is no further one.
static void finish_watch(Watch *w, u32 bytes, u32 error, Snapshot *now) {
    uintptr_t event = w->op[OV_EVENT] & ~(uintptr_t)1;
    w->op[1] = bytes;
    __atomic_store_n(w->op, error ? 0xc0000120 : 0, __ATOMIC_RELEASE);
    if (w->routine) wxe_queue_transfer(w->owner, w->routine, error, bytes, w->op);
    else if (event) SetEvent(event);
    if (w->port) post_packet(w->port, bytes, w->key, (uintptr_t)w->op, error);
    if (w->before != now) discard(w->before);
    if (now) keep(w, now);
    w->op = NULL;
    --watch_count;
}

// Looks at one folder, if it is time.
static void poll_watch(Watch *w) {
    u32 begin = GetTickCount();
    if (begin - w->checked < w->pause) return;
    Snapshot *now = NULL;
    u32 error = snapshot(w, &now);
    u32 bytes = error ? 0 : compare_snapshot(w, now);
    if (bytes || error) {
        finish_watch(w, bytes == UINT32_MAX ? 0 : bytes, error, now);
        return;
    }
    discard(w->before);
    w->before = now;
    w->checked = GetTickCount();
    u32 pause = (w->checked - begin) * 10;
    w->pause = pause < PAUSE ? PAUSE : pause > LONGEST_PAUSE ? LONGEST_PAUSE : pause;
}

static int poll_watches(uintptr_t port) {
    int active = 0;
    if (!__atomic_load_n(&watch_count, __ATOMIC_ACQUIRE)) return 0;
    lock_watches();
    for (unsigned i = 0; i < WATCHES; i++) {
        Watch *w = &watches[i];
        if (!w->op || w->blocking || w->port != port) continue;
        active = 1;
        poll_watch(w);
    }
    unlock_watches();
    return active;
}

// Serves the requests without a completion port. It stays for a while, since
// the next request often follows soon.
static u32 __stdcall serve_watches(void *unused) {
    (void)unused;
    for (u32 idle = 0;; ++idle) {
        if (poll_watches(0)) idle = 0;
        Sleep(50);
        if (idle < 40) continue;
        lock_watches();
        int needed = 0;
        for (unsigned i = 0; i < WATCHES; ++i) needed |= watches[i].op && !watches[i].blocking && !watches[i].port;
        if (!needed) watcher = 0;
        unlock_watches();
        if (!needed) return 0;
        idle = 0;
    }
}
// Called with the lock held.
static u32 start_watcher(void) {
    if (watcher) return 0;
    uintptr_t thread = CreateThread(NULL, 0, serve_watches, NULL, 0, NULL);
    if (!thread) return GetLastError();
    dispatch_close(thread);
    watcher = 1;
    return 0;
}

// Without OVERLAPPED, or on a handle that was not opened for it, the call
// ends with the change, with CancelIoEx or with the handle.
static int wait_for_change(const uintptr_t *op) {
    while (__atomic_load_n(op, __ATOMIC_ACQUIRE) == 0x103) {
        lock_watches();
        for (unsigned i = 0; i < WATCHES; ++i)
            if (watches[i].op == op) poll_watch(&watches[i]);
        unlock_watches();
        if (__atomic_load_n(op, __ATOMIC_ACQUIRE) == 0x103) Sleep(50);
    }
    return op[0] ? fail(995) : 1;
}

int WIN(ReadDirectoryChangesW, 32) ReadDirectoryChangesW(uintptr_t file, u32 *buf, u32 bytes, int subtree,
                                                         u32 mask, u32 *count, uintptr_t *op, void *callback) {
    if (!buf || ((uintptr_t)buf & 3) || bytes < 12 || !mask)
        return fail(87);
    // libuv always asks for access times (0x20) and permissions (0x100) as
    // well. They are not reported, but everything else is.
    if ((mask & ~0x17fu) || !(mask & 0x5f))
        return fail(50);
    // 1168: opened for overlapped calls, but at no port. 50: not opened for them.
    uint64_t binding[2] = {0, 0};
    u32 unbound = WxeDescriptor(file, 4, U(binding));
    if (unbound) binding[0] = binding[1] = 0;
    int blocking = !op || (unbound && unbound != 1168);
    if (callback && (blocking || !unbound)) return fail(87);
    uintptr_t own[OV_EVENT + 1] = {0}, *request = blocking ? own : op;
    uintptr_t event = blocking ? 0 : op[OV_EVENT];
    Watch w = {.file = file, .port = blocking || event & 1 ? 0 : (uintptr_t)binding[0], .key = (uintptr_t)binding[1], .op = request,
               .out = buf, .capacity = bytes, .mask = mask, .checked = GetTickCount(), .owner = GetCurrentThreadId(),
               .recursive = subtree, .routine = callback, .pause = PAUSE, .blocking = blocking};
    u32 error = 0;
    lock_watches();
    Watch *slot = NULL;
    for (unsigned i = 0; i < WATCHES; ++i) {
        if (watches[i].op == request) error = 87;
        if (!watches[i].op)
            slot = &watches[i];
    }
    if (!error && !slot) error = 8;
    if (!error && !blocking && !w.port) error = start_watcher();
    if (!error && !callback && (event & ~(uintptr_t)1) && !ResetEvent(event & ~(uintptr_t)1)) error = 6;
    if (!error && (w.before = take_kept(&w))) w.pause = 0;
    if (!error && !w.before) error = snapshot(&w, &w.before);
    if (!error) {
        request[1] = 0;
        request[0] = 0x103;
        *slot = w;
        ++watch_count;
    }
    unlock_watches();
    if (error) return fail(error);
    if (!blocking) {
        if (w.port) wake_port(w.port);
        return 1;
    }
    int ok = wait_for_change(own);
    if (count) *count = (u32)own[1];
    if (op) {
        op[1] = own[1];
        op[0] = own[0];
        if (op[OV_EVENT] & ~(uintptr_t)1) SetEvent(op[OV_EVENT] & ~(uintptr_t)1);
    }
    return ok;
}

// Ends the requests of a directory. Returns whether there were any.
int wxe_end_watches(uintptr_t file, uintptr_t *op, int current_thread_only) {
    u32 tid = GetCurrentThreadId();
    int found = 0;
    lock_watches();
    for (unsigned i = 0; i < WATCHES; ++i) {
        Watch *w = &watches[i];
        if (!w->op || w->file != file || (op && w->op != op) ||
            (current_thread_only && tid != w->owner))
            continue;
        finish_watch(w, 0, 995, w->before);
        found = 1;
    }
    unlock_watches();
    return found;
}

#ifndef _M_IX86
static int cancel_requests(uintptr_t file, uintptr_t *op, int current_thread_only) {
    if ((file >> 24) == 0x4e) { // a socket
        typedef int (*Cancel)(uintptr_t, const uintptr_t *);
        Cancel cancel = (Cancel)socket_provider("WxeCancelSocket");
        return (cancel && cancel(file, op)) || current_thread_only ? 1 : fail(1168);
    }
    u32 kind = GetFileType(file);
    if (kind == 3) return cancel_reads(file, op, current_thread_only);
    if (kind != 1)
        return fail(6);
    int found = wxe_end_watches(file, op, current_thread_only);
    // CancelIo also succeeds when the issuing thread has no pending I/O.
    return (found || current_thread_only) ? 1 : fail(1168);
}

__declspec(dllexport) int CancelIo(uintptr_t file) {
    return cancel_requests(file, NULL, 1);
}
__declspec(dllexport) int CancelIoEx(uintptr_t file, uintptr_t *op) {
    return cancel_requests(file, op, 0);
}

// The first two fields of OVERLAPPED are the request's IO_STATUS_BLOCK.
// Completing a cancelled request and completing the cancellation itself
// are distinct operations. Only the original request receives CANCELLED.
__declspec(dllexport) u32 NtCancelIoFileEx(uintptr_t file, uintptr_t *request,
                                        uintptr_t *result) {
    if (!result)
        return 0xc000000d; // STATUS_INVALID_PARAMETER
    if ((file & ~DISPATCH_ID_MASK) == DISPATCH_AFD) return afd_cancel(file, request, result);
    u32 saved = GetLastError();
    u32 status = 0;
    if (!cancel_requests(file, request, 0))
        status = GetLastError() == 1168 ? 0xc0000225 : 0xc0000008;
    result[0] = status;
    result[1] = 0;
    SetLastError(saved);
    return status;
}

#endif

// A file, folder or port is closed.
void cancel_watches(uintptr_t handle) {
    if (!__atomic_load_n(&watch_count, __ATOMIC_ACQUIRE) && !__atomic_load_n(&kept_count, __ATOMIC_ACQUIRE)) return;
    lock_watches();
    for (unsigned i = 0; i < WATCHES; ++i) {
        Watch *w = &watches[i];
        if (kept[i].file == handle) forget(&kept[i]);
        if (!w->op || !handle) continue;
        if (w->port == handle) w->port = 0;
        else if (w->file != handle) continue;
        finish_watch(w, 0, 995, NULL);
    }
    unlock_watches();
}
