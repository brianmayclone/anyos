// SPDX-License-Identifier: MIT
// Winsock 1.1 for programs with a message loop: events of a socket and the end
// of a name lookup arrive as window messages. Included by ws2_32.c.
#pragma once

typedef intptr_t Extra;
#ifdef _M_IX86
extern int API PostMessageW(uintptr_t, unsigned, uintptr_t, Extra);
static int post_message(uintptr_t window, unsigned message, uintptr_t wide, Extra extra) {
    return PostMessageW(window, message, wide, extra);
}
#else
// A program without windows does not have to load USER32.
IMPORT uintptr_t GetModuleHandleW(const Unit *);
IMPORT void *GetProcAddress(uintptr_t, const char *);
static int post_message(uintptr_t window, unsigned message, uintptr_t wide, Extra extra) {
    static const Unit user32[] = {'u', 's', 'e', 'r', '3', '2', '.', 'd', 'l', 'l', 0};
    typedef int (*Post)(uintptr_t, unsigned, uintptr_t, Extra);
    static Post known;
    Post post = __atomic_load_n(&known, __ATOMIC_ACQUIRE);
    if (!post) {
        uintptr_t module = GetModuleHandleW(user32);
        if (!module || !(post = (Post)GetProcAddress(module, "PostMessageW"))) return 0;
        __atomic_store_n(&known, post, __ATOMIC_RELEASE);
    }
    return post(window, message, wide, extra);
}
#endif

int API WSAAsyncSelect(Socket h, uintptr_t window, unsigned message, int mask) {
    if (!window) return socket_error(WSAEINVAL);
    return select_events(h, WINDOW_EVENT, window, message, (unsigned)mask & ~(unsigned)FD_OOB);
}

// ---- Lookups in the background
typedef struct {
    uintptr_t id, window;
    uintptr_t *running; // holds the id until the end or a cancellation
    unsigned message, error;
    char *out;
    int room;
    char name[255];
} NameRequest;
enum { REQUESTS = 16, NO_BUFFERS = 10055, NO_DATA = 11004 };
static uintptr_t requests[REQUESTS]; // 0 for a free entry
static unsigned request_serial;
static uint8_t request_lock;
static void enter_requests(void) {
    while (__atomic_test_and_set(&request_lock, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void leave_requests(void) { __atomic_clear(&request_lock, __ATOMIC_RELEASE); }

// The result with everything it points to lies in the buffer of the caller.
typedef struct {
    struct HostEntry entry;
    char *no_alias;
    uint8_t *addresses[2], ip[4];
    char name[];
} HostRecord;

static unsigned API request_worker(void *arg) {
    NameRequest *job = arg;
    struct HostEntry *found = job->error ? NULL : gethostbyname(job->name);
    unsigned error = job->error ? job->error : found ? 0 : GetLastError(), size = 0;
    if (found) {
        while (found->name[size]) ++size;
        size += (unsigned)offsetof(HostRecord, name) + 1;
        if (job->room < (int)size) error = NO_BUFFERS;
    }
    enter_requests();
    if (*job->running == job->id) { // not cancelled
        if (found && !error) {
            HostRecord *r = (HostRecord *)job->out;
            for (unsigned i = 0; i < size - offsetof(HostRecord, name); ++i) r->name[i] = found->name[i];
            for (unsigned i = 0; i < 4; ++i) r->ip[i] = found->addresses[0][i];
            r->no_alias = NULL;
            r->addresses[0] = r->ip;
            r->addresses[1] = NULL;
            r->entry = (struct HostEntry){r->name, &r->no_alias, INET, 4, r->addresses};
        }
        post_message(job->window, job->message, job->id, (Extra)(error << 16 | (size & 0xffff)));
        *job->running = 0;
    }
    leave_requests();
    HeapFree(GetProcessHeap(), 0, job);
    return 0;
}

static uintptr_t look_up(uintptr_t window, unsigned message, const char *name, char *out, int room, unsigned error) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return SetLastError(WSANOTINITIALISED), 0;
    if (!window || !out || !name) return SetLastError(window ? WSAEFAULT : WSAEINVAL), 0;
    NameRequest *job = HeapAlloc(GetProcessHeap(), 8, sizeof *job);
    if (!job) return SetLastError(NO_BUFFERS), 0;
    job->window = window, job->message = message, job->error = error, job->out = out, job->room = room;
    unsigned n = 0;
    for (; name[n] && n < sizeof job->name - 1; ++n) job->name[n] = name[n];
    if (name[n]) job->error = WSAHOST_NOT_FOUND;
    enter_requests();
    for (unsigned i = 0; i < REQUESTS && !job->running; ++i)
        if (!requests[i]) job->running = requests + i;
    const uintptr_t id = job->id = (++request_serial & 0x7fff) + 1;
    if (job->running) *job->running = id;
    leave_requests();
    unsigned failure = 10035; // WSAEWOULDBLOCK: too many at once
    if (job->running) {
        uintptr_t thread = CreateThread(NULL, 0, request_worker, job, 0, NULL);
        if (thread) return CloseHandle(thread), id;
        failure = NO_BUFFERS;
        enter_requests();
        *job->running = 0;
        leave_requests();
    }
    HeapFree(GetProcessHeap(), 0, job);
    return SetLastError(failure), 0;
}
uintptr_t API WSAAsyncGetHostByName(uintptr_t window, unsigned message, const char *name, char *out, int room) {
    return look_up(window, message, name, out, room, 0);
}
// There are no reverse requests, no services and no protocols file. The answer
// is the documented "no such record", as from the functions that wait.
uintptr_t API WSAAsyncGetHostByAddr(uintptr_t window, unsigned message, const char *address, int size, int kind,
                                    char *out, int room) {
    (void)size, (void)kind;
    return look_up(window, message, address ? "" : NULL, out, room, WSAHOST_NOT_FOUND);
}
uintptr_t API WSAAsyncGetServByName(uintptr_t window, unsigned message, const char *name, const char *protocol,
                                    char *out, int room) {
    (void)protocol;
    return look_up(window, message, name, out, room, NO_DATA);
}
uintptr_t API WSAAsyncGetServByPort(uintptr_t window, unsigned message, int port, const char *protocol, char *out,
                                    int room) {
    (void)port, (void)protocol;
    return look_up(window, message, "", out, room, NO_DATA);
}
uintptr_t API WSAAsyncGetProtoByName(uintptr_t window, unsigned message, const char *name, char *out, int room) {
    return look_up(window, message, name, out, room, NO_DATA);
}
uintptr_t API WSAAsyncGetProtoByNumber(uintptr_t window, unsigned message, int number, char *out, int room) {
    (void)number;
    return look_up(window, message, "", out, room, NO_DATA);
}
int API WSACancelAsyncRequest(uintptr_t id) {
    int found = 0;
    enter_requests();
    for (unsigned i = 0; id && i < REQUESTS; ++i)
        if (requests[i] == id) requests[i] = 0, found = 1;
    leave_requests();
    return found ? 0 : socket_error(WSAEINVAL);
}

// Calls that wait never run a message loop here, so there is nothing to hook.
int API WSAIsBlocking(void) { return 0; }
int API WSACancelBlockingCall(void) { return socket_error(WSAEINVAL); }
void *API WSASetBlockingHook(void *hook) { return (void)hook, SetLastError(10045), NULL; } // WSAEOPNOTSUPP
int API WSAUnhookBlockingHook(void) { return 0; }
