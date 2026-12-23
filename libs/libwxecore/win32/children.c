// SPDX-License-Identifier: MIT
// The initial thread and process have independent handles but one lifetime.
// Only the native loader can create the child. Cache its actual exit code
// while either handle survives, serializing poll and close across threads.
#include "dispatcher.h"

#ifdef _M_IX86
#define WxeSpawnChild(app, args, wide, fds) wxe_call(0x29f, U(app), U(args), wide, U(fds))
#define WxePollIdle(tid, code) wxe_call(0x2db, tid, U(code), 0, 0)
#define WxePollChild(tid, code, detach) wxe_call(0x2a0, tid, U(code), detach, 0)
#else
DISPATCH_IMPORT uint64_t WxeSpawnChild(const void *, const void *, int, const void *);
DISPATCH_IMPORT u32 WxePollIdle(u32, u32 *);
DISPATCH_IMPORT u32 WxePollChild(u32, u32 *, u32);
DISPATCH_IMPORT const uint8_t *RtlGetCurrentPeb(void);
#endif
DISPATCH_IMPORT u32 __stdcall GetCurrentProcessId(void);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
#ifndef _M_IX86
#include "loader_lock.h"
#endif
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT u32 __stdcall ExpandEnvironmentStringsW(const u16 *, u16 *, u32);

typedef struct {
    u32 size;
    void *reserved, *desktop, *title;
    u32 x, y, width, height, cols, rows, fill, flags;
    u16 show, reserved_size;
    void *reserved_data;
    uintptr_t standard[3];
} Startup;
typedef struct {
    uintptr_t process, thread;
    u32 pid, tid;
} Result;
_Static_assert(sizeof(Startup) == (sizeof(void *) == 4 ? 68 : 104), "STARTUPINFO");
_Static_assert(sizeof(Result) == (sizeof(void *) == 4 ? 16 : 24), "PROCESS_INFORMATION");

enum { COUNT = 64 };
typedef struct {
    uintptr_t handle;
    u32 tid, open, done, code, priority;
#ifdef _WIN64
    uintptr_t job;
    uintptr_t copies[16];
    uintptr_t own; // kernel handle, keeps the process known after its end
#endif
} Child;
static Child children[COUNT];
static u32 lock, generation;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }

// Keep the low bit for the initial thread and the next six for the slot.
// The remaining bits distinguish handles from earlier uses of the slot.
// In Child.open, bits 0 and 1 retain the original handles, bits 2 and 3
// are reserved for launch and job membership, and higher bits own copies.
static u32 reference(Child *c, uintptr_t h) {
    if (c->handle == (h & ~(uintptr_t)1))
        return c->open & (1u << (h & 1));
#ifdef _WIN64
    for (unsigned i = 0; i < 16; ++i)
        if ((c->open & (16u << i)) && c->copies[i] == h)
            return 16u << i;
#endif
    return 0;
}
static Child *lookup(uintptr_t h) {
    Child *c = children + ((h >> 1) & (COUNT - 1));
    if (reference(c, h))
        return c;
    SetLastError(6);
    return NULL;
}

#ifdef _WIN64
DISPATCH_IMPORT int WxeNativeDuplicate(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
DISPATCH_IMPORT uintptr_t OpenProcess(u32, int, u32);
static int is_child(uintptr_t h) { return (h & ~DISPATCH_ID_MASK) == DISPATCH_CHILD; }
// CreateProcess handles belong to this module. The kernel needs one of its
// own to reach the process. It stays valid after the end of the child.
static uintptr_t child_handle(uintptr_t h, u32 access, int inherit, unsigned thread) {
    enter();
    Child *child = (h & 1) != thread ? NULL : lookup(h);
    uintptr_t process = 0;
    if (child && !(child->own && WxeNativeDuplicate(UINTPTR_MAX, child->own, UINTPTR_MAX, &process,
                                                    access, inherit, 0)))
        process = OpenProcess(access, inherit, child->tid);
    u32 error = !child ? 6 : GetLastError();
    leave();
    if (!process) SetLastError(error);
    return process;
}
uintptr_t wxe_child_process(uintptr_t h, u32 access, int inherit) { return child_handle(h, access, inherit, 0); }
int wxe_is_child(uintptr_t h) { return is_child(h); }
// The same for the handle of its first thread.
uintptr_t wxe_child_owner(uintptr_t thread, u32 access) { return child_handle(thread, access, 0, 1); }
__declspec(dllexport) int WxeDispatchDuplicate(uintptr_t src, uintptr_t object, uintptr_t dst,
                                              uintptr_t *out, u32 access, int inherit, u32 flags) {
    enum { DUP_HANDLE = 0x40, ALL_ACCESS = 0x1fffff, CLOSE_SOURCE = 1, SAME_ACCESS = 2 };
    if ((object & ~DISPATCH_ID_MASK) == DISPATCH_TOKEN && src == UINTPTR_MAX)
        return wxe_duplicate_token(src, object, dst, out, access, inherit, flags);
    if (is_child(src) || is_child(dst)) {
        uintptr_t from = is_child(src) ? wxe_child_process(src, DUP_HANDLE, 0) : src;
        uintptr_t to = from && is_child(dst) ? wxe_child_process(dst, DUP_HANDLE, 0) : dst;
        int ok = from && (to || !dst) && WxeDispatchDuplicate(from, object, to, out, access, inherit, flags);
        u32 error = ok ? 0 : GetLastError();
        if (from && from != src) dispatch_close(from);
        if (to && to != dst) dispatch_close(to);
        if (!ok) SetLastError(error);
        return ok;
    }
    if (is_child(object) && !(object & 1) && src == UINTPTR_MAX &&
        (dst != UINTPTR_MAX || inherit || !(flags & SAME_ACCESS))) {
        if (dst == UINTPTR_MAX && !out) {
            SetLastError(87);
            return 0;
        }
        uintptr_t process = wxe_child_process(object, flags & SAME_ACCESS ? ALL_ACCESS : access, inherit);
        if (!process) return 0;
        int ok = 1;
        if (dst == UINTPTR_MAX) *out = process;
        else ok = WxeNativeDuplicate(src, process, dst, out, access, inherit, SAME_ACCESS | CLOSE_SOURCE);
        if (ok && (flags & CLOSE_SOURCE)) dispatch_close(object);
        return ok;
    }
    if ((object & ~DISPATCH_ID_MASK) != DISPATCH_CHILD)
        return WxeNativeDuplicate(src, object, dst, out, access, inherit, flags);
    if (!out || (flags & ~3u)) {
        SetLastError(87);
        return 0;
    }
    if (src != UINTPTR_MAX || dst != UINTPTR_MAX || !(flags & 2) || inherit) {
        SetLastError(50);
        return 0;
    }
    enter();
    Child *c = lookup(object);
    if (!c) {
        leave();
        return 0;
    }
    unsigned slot = 0;
    while (slot < 16 && (c->open & (16u << slot))) ++slot;
    if (slot == 16) {
        leave();
        SetLastError(4);
        return 0;
    }
    uintptr_t h;
    do {
        h = DISPATCH_CHILD | ((++generation << 7) & DISPATCH_ID_MASK) | (object & 127);
    } while ((h & ~(uintptr_t)1) == c->handle || reference(c, h));
    c->copies[slot] = h;
    c->open |= 16u << slot;
    if (flags & 1) c->open &= ~reference(c, object);
    leave();
    *out = h;
    return 1;
}
#endif

static int has_process_handle(Child *c) {
    if (c->open & 1) return 1;
#ifdef _WIN64
    for (unsigned i = 0; i < 16; ++i)
        if ((c->open & (16u << i)) && !(c->copies[i] & 1))
            return 1;
#endif
    return 0;
}

// The user of a process and its session, for a handle that may query it.
#ifdef _M_IX86
extern u32 __stdcall OpenProcess(u32, int, u32);
int wxe_process_owner(uintptr_t process, u32 *out) { return wxe_call(0x2dd, process, 3, U(out), 0); }
#else
DISPATCH_IMPORT int WxeProcessPrincipal(uintptr_t, u32 *);
DISPATCH_IMPORT int WxeNativeExitCode(uintptr_t, u32 *);
int wxe_process_owner(uintptr_t process, u32 *out) { return WxeProcessPrincipal(process, out); }
#endif

int WIN(ProcessIdToSessionId, 8) ProcessIdToSessionId(u32 pid, u32 *session) {
    if (!pid || !session) {
        SetLastError(87);
        return 0;
    }
    // The WXE loader uses the caller's desktop for owned children.
    if (pid != GetCurrentProcessId()) {
        enter();
        unsigned i = 0;
        while (i < COUNT && (children[i].tid != pid || !has_process_handle(&children[i])))
            i++;
        leave();
        if (i == COUNT) {
            u32 owner[2];
            uintptr_t process = OpenProcess(0x1000, 0, pid);
            int known = process && wxe_process_owner(process, owner);
            if (process)
                dispatch_close(process);
            if (known)
                *session = owner[1];
            return known;
        }
    }
#ifdef _M_IX86
    *session = DWORD(DWORD(teb() + 0x30) + 0x1d4);
#else
    const uint8_t *peb = RtlGetCurrentPeb();
    if (!peb) {
        SetLastError(31);
        return 0;
    }
    *session = *(const u32 *)(peb + 0x2c0);
#endif
    return 1;
}

#include "window_station.h"
#ifdef _WIN64
#include "jobs.h"
#endif

static u32 unit(const void *p, unsigned pos, int wide) {
    return wide ? ((const u16 *)p)[pos] : ((const uint8_t *)p)[pos];
}
DISPATCH_IMPORT u32 __stdcall GetFileAttributesA(const char *);
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);

// Only CreateProcess with a NULL application may need to extend argv[0].
// Some launchers pass a full unquoted path followed by switches. Never
// synthesize a shorter .exe name, or consume arguments after an explicit
// executable boundary. Do not apply this fallback to service commands.
static void absolute_image(const void *line, int wide, u16 name[512], const void **tail) {
    unsigned start = 0;
    while (unit(line, start, wide) == ' ' || unit(line, start, wide) == '\t')
        ++start;
    u32 drive = unit(line, start, wide) | 32;
    if (drive < 'a' || drive > 'z' || unit(line, start + 1, wide) != ':' ||
        (unit(line, start + 2, wide) != '\\' && unit(line, start + 2, wide) != '/'))
        return;
    unsigned width = wide ? 2 : 1;
    const uint8_t *path = (const uint8_t *)line + start * width;
    int space = 0;
    for (unsigned n = 3; n < 512; ++n) {
        u32 c = unit(path, n, wide);
        if (c == '"' || c == ':' || (space && c == '/' && unit(path, n - 1, wide) == ' '))
            return;
        if (c && c != ' ' && c != '\t')
            continue;
        if (n >= 4 && unit(path, n - 4, wide) == '.' &&
            (unit(path, n - 3, wide) | 32) == 'e' &&
            (unit(path, n - 2, wide) | 32) == 'x' &&
            (unit(path, n - 1, wide) | 32) == 'e') {
            if (!space)
                return;
            for (unsigned i = 0; i < n * width; ++i)
                ((uint8_t *)name)[i] = path[i];
            if (wide) name[n] = 0;
            else ((uint8_t *)name)[n] = 0;
            while (unit(path, n, wide) == ' ' || unit(path, n, wide) == '\t')
                ++n;
            *tail = unit(path, n, wide) ? path + n * width : NULL;
            return;
        }
        if (!c || c == '\t')
            return;
        if (!space) {
            u32 attr = wide ? GetFileAttributesW(name) : GetFileAttributesA((const char *)name);
            if (attr != UINT32_MAX && !(attr & 16))
                return;
            space = 1;
        }
    }
}

// Keep CreateProcess and the WXE service loader on the same quoted
// executable/argument boundary. Neither command line invokes a shell.
int wxe_split_executable(const void *line, int wide, u16 name[512], const void **tail) {
    *tail = NULL;
    if (line) {
        unsigned n = 0, i = 0;
        int quoted = 0;
        while (unit(line, i, wide) == ' ' || unit(line, i, wide) == '\t')
            i++;
        while (unit(line, i, wide)) {
            u32 ch = unit(line, i++, wide);
            if (ch == '"') {
                quoted = !quoted;
                continue;
            }
            if (!quoted && (ch == ' ' || ch == '\t'))
                break;
            if (n >= 511) {
                SetLastError(206);
                return 0;
            }
            if (wide)
                name[n++] = ch;
            else
                ((uint8_t *)name)[n++] = ch;
        }
        if (quoted) {
            SetLastError(87);
            return 0;
        }
        if (wide)
            name[n] = 0;
        else
            ((uint8_t *)name)[n] = 0;
        while (unit(line, i, wide) == ' ' || unit(line, i, wide) == '\t')
            i++;
        if (unit(line, i, wide))
            *tail = (const uint8_t *)line + i * (wide ? 2 : 1);
    }
    return 1;
}
// The list resides in caller-owned storage. As with STARTUPINFOEX, the
// caller retains each value buffer through the last launch using the list.
typedef struct {
    u32 magic, capacity;
    const uintptr_t *handles;
    uintptr_t count;
    u32 require_no_shadow_stack;
} StartupAttributes;
#ifdef _WIN64
enum { STARTUP_MAGIC = 0x57584541 };
int WIN(InitializeProcThreadAttributeList, 16)
InitializeProcThreadAttributeList(StartupAttributes *list, u32 count, u32 flags, uintptr_t *bytes) {
    if (!bytes || flags || count > 32) {
        SetLastError(87);
        return 0;
    }
    if (!list || *bytes < sizeof(*list)) {
        *bytes = sizeof(*list);
        SetLastError(122);
        return 0;
    }
    *list = (StartupAttributes){STARTUP_MAGIC, count, NULL, 0, 0};
    *bytes = sizeof(*list);
    return 1;
}
void WIN(DeleteProcThreadAttributeList, 4) DeleteProcThreadAttributeList(StartupAttributes *list) {
    if (list)
        *list = (StartupAttributes){0};
}
int WIN(UpdateProcThreadAttribute, 28)
UpdateProcThreadAttribute(StartupAttributes *list, u32 flags, uintptr_t key, const void *value,
                          uintptr_t bytes, void *previous, uintptr_t *returned) {
    if (!list || list->magic != STARTUP_MAGIC || !list->capacity || flags || !value ||
        previous || returned) {
        SetLastError(87);
        return 0;
    }
    if (key == 0x20007) { // PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY
        if (bytes != 2 * sizeof(uint64_t)) {
            SetLastError(87);
            return 0;
        }
        // Only accept the exact USER_SHADOW_STACKS_ALWAYS_OFF constraint.
        // The native loader must confirm it can meet it without changes.
        const uint64_t *policy = value;
        if (policy[0] || policy[1] != (2ULL << 28)) {
            SetLastError(50);
            return 0;
        }
        if (list->require_no_shadow_stack) {
            SetLastError(698);
            return 0;
        }
        if (list->capacity <= (list->handles != NULL)) {
            SetLastError(87);
            return 0;
        }
        list->require_no_shadow_stack = 1;
        return 1;
    }
    if (key != 0x20002) { // PROC_THREAD_ATTRIBUTE_HANDLE_LIST
        // Never discard an unsupported mitigation or security request.
        SetLastError(50);
        return 0;
    }
    if (!bytes || bytes % sizeof(uintptr_t) || bytes / sizeof(uintptr_t) > 4096) {
        SetLastError(87);
        return 0;
    }
    if (list->handles) {
        SetLastError(698); // ERROR_OBJECT_NAME_EXISTS
        return 0;
    }
    if (list->capacity <= list->require_no_shadow_stack) {
        SetLastError(87);
        return 0;
    }
    list->handles = value;
    list->count = bytes / sizeof(uintptr_t);
    return 1;
}
#endif

static int launch(const void *app, const void *tail, const void *cwd, const u32 *streams,
                  const void *environment, Result *out, int wide, u32 flags,
                  const StartupAttributes *attributes, const uint64_t *limits);
// Attributes that ask for nothing beyond the default: no access list and a
// handle that is not inherited. As in Windows the length does not matter.
static int default_security(const void *attributes) {
    const struct { u32 length; const void *descriptor; int inherit; } *a = attributes;
    return !a || (!a->descriptor && !a->inherit);
}
static int spawn(const void *app, const void *line, void *pa, void *ta, int inherit, u32 flags,
                 const void *env, const void *cwd, const Startup *startup, Result *out, int wide,
                 const uint64_t *limits) {
    if (!startup || startup->size < sizeof(*startup) || !out || (!app && !line)) {
        SetLastError(87);
        return 0;
    }
    // WXE opens windows in their normal state. STARTF_USESHOWWINDOW
    // with SW_SHOWNORMAL requests exactly that, without inheriting any
    // handles. Keep rejecting hidden, minimized and maximized startup.
    // WXE never starts a busy cursor, matching STARTF_FORCEOFFFEEDBACK.
    const u32 use_show = 0x1, no_feedback = 0x80, use_std = 0x100;
    const u32 unicode_environment = 0x400;
    const u32 normal = 0x20, above = 0x8000;
    u32 allowed = 0x08000000u | normal | above | unicode_environment;
    const StartupAttributes *attributes = NULL;
#ifdef _WIN64
    const u32 suspended = 4;
    allowed |= 0x80000 | suspended; // EXTENDED_STARTUPINFO_PRESENT
    if (flags & 0x80000) {
        if (startup->size != sizeof(Startup) + sizeof(void *)) {
            SetLastError(87);
            return 0;
        }
        attributes = *(const StartupAttributes *const *)(startup + 1);
        if (attributes && (attributes->magic != STARTUP_MAGIC ||
                           (attributes->handles && !inherit))) {
            SetLastError(87);
            return 0;
        }
    }
#endif
    if ((flags & (normal | above)) == (normal | above)) {
        SetLastError(87);
        return 0;
    }
#ifdef _M_IX86
    // A fresh PE32 process already initializes its error mode to zero.
    allowed |= 0x04000000u; // CREATE_DEFAULT_ERROR_MODE
#endif
    if (!default_security(pa) || !default_security(ta) || (flags & ~allowed) || (env && !(flags & unicode_environment)) ||
        (startup->flags & ~(use_show | no_feedback | use_std)) ||
        ((startup->flags & use_show) && startup->show != 1)) {
        SetLastError(50);
        return 0;
    }
    u16 name[512];
    const void *tail = NULL;
    if (!wxe_split_executable(line, wide, name, &tail))
        return 0;
    if (!app) {
        if (tail)
            absolute_image(line, wide, name, &tail);
        app = name;
    }
    if (!app || !unit(app, 0, wide)) {
        SetLastError(87);
        return 0;
    }
    u32 streams[3] = {0, 1, 2};
    // A stream that the child cannot use, because it is invalid or not
    // inherited, becomes the null device. Its slot must not stay free for a
    // file that the child opens later.
    static const struct { u32 length; const void *descriptor; int inherit; } inherited = {sizeof inherited, NULL, 1};
    uintptr_t null = 0;
    StartupAttributes only = {0};
    if (startup->flags & use_std) {
        for (u32 i = 0; i < 3; ++i) {
            uintptr_t value = startup->standard[i];
            // GetStartupInfoW uses slots 0..2 on PE32 and console pseudo-
            // handles on Win64. Neither needs descriptor inheritance when
            // unchanged. Never pass a redirected handle without inheritance.
#ifdef _M_IX86
            uintptr_t standard = i;
#else
            uintptr_t standard = (uintptr_t)-10 - i;
#endif
            if (value == UINTPTR_MAX || (sizeof value == 8 && !value) || (!inherit && value != standard)) {
                if (!null) null = CreateFileW(u"NUL", 0xc0000000u, 3, &inherited, 3, 0, 0);
                if (null == UINTPTR_MAX) return 0;
                value = null;
            }
            // Win64 GetStdHandle returns sign-extended console constants.
            if (value >= (uintptr_t)-12 && value <= (uintptr_t)-10)
                value = (uintptr_t)-10 - value;
            if (value > UINT32_MAX) {
                if (null) CloseHandle(null);
                SetLastError(6);
                return 0;
            }
            streams[i] = (u32)value;
        }
    }
    uint64_t handles[64];
    if (null) {
        // Hand over the null device and whatever the caller allowed.
        u32 count = 0;
        if (attributes) only = *attributes;
        if (!inherit || only.handles) {
            if (only.count >= 64) {
                CloseHandle(null);
                SetLastError(8);
                return 0;
            }
            for (; count < only.count; ++count) handles[count] = only.handles[count];
            handles[count++] = null;
            only.handles = (const void *)handles;
            only.count = count;
            attributes = &only;
        }
    }
    int started = launch(app, tail, cwd, inherit || null ? streams : NULL, env, out, wide, flags, attributes, limits);
    if (null) {
        u32 error = started ? 0 : GetLastError();
        CloseHandle(null);
        if (error) SetLastError(error);
    }
    return started;
}
static int launch(const void *app, const void *tail, const void *cwd, const u32 *streams,
                  const void *environment, Result *out, int wide, u32 flags,
                  const StartupAttributes *attributes, const uint64_t *limits) {
    int above = !!(flags & 0x8000);
#ifdef _WIN64
    poll_jobs(0);
#endif
    enter();
    unsigned slot = 0;
    while (slot < COUNT && children[slot].open)
        slot++;
    if (slot == COUNT) {
        leave();
        SetLastError(4);
        return 0;
    }
    Child *child = children + slot;
    child->open = 4; // Reserve the slot while the native loader is running.
#ifdef _WIN64
    uintptr_t old = child->own; // left behind by a job member
    child->own = 0;
    leave();
    if (old) dispatch_close(old);
#else
    leave();
#endif
    uint64_t options[6] = {(uintptr_t)streams, (uintptr_t)cwd, (uintptr_t)environment,
                           attributes ? (uintptr_t)attributes->handles : 0,
                           attributes ? attributes->count : 0, limits ? *limits : 0};
    u32 mode = wide | (cwd ? 2 : 0) | (environment ? 4 : 0) | (above ? 8 : 0);
    if (options[3])
        mode |= 16;
    if (attributes && attributes->require_no_shadow_stack)
        mode |= 32;
#ifdef _WIN64
    if (flags & 4) mode |= 128;
    if (limits) mode |= 256;
    mode |= 64; // the result also carries a kernel handle
#endif
    uint64_t spawned = WxeSpawnChild(app, tail, mode, (mode & (22 | 256)) ? (const void *)options : streams);
    u32 tid = (u32)spawned;
    enter();
    if (!tid) {
        child->open = 0;
        leave();
        SetLastError(2);
        return 0;
    }
    uintptr_t handle = DISPATCH_CHILD | ((++generation << 7) & DISPATCH_ID_MASK) | (slot << 1);
    *child = (Child){handle, tid, 3, 0, 0, above ? 0x8000u : 0x20u};
#ifdef _WIN64
    child->own = spawned >> 32;
#endif
    leave();
    *out = (Result){handle, handle + 1, tid, tid};
    return 1;
}
int WIN(CreateProcessW, 40) CreateProcessW(const u16 *app, u16 *line, void *pa, void *ta, int inherit,
                                           u32 flags, void *env, const u16 *cwd, Startup *si, Result *out) {
    return spawn(app, line, pa, ta, inherit, flags, env, cwd, si, out, 1, NULL);
}
int WIN(CreateProcessA, 40) CreateProcessA(const char *app, char *line, void *pa, void *ta, int inherit,
                                           u32 flags, void *env, const char *cwd, Startup *si, Result *out) {
    return spawn(app, line, pa, ta, inherit, flags, env, cwd, si, out, 0, NULL);
}

#ifdef _WIN64
// Processes always run as their creator. A token of another user is refused,
// a restricted one limits the new process.
int wxe_own_primary_token(uintptr_t token, uint64_t *limits);
int WIN(CreateProcessAsUserW, 44)
CreateProcessAsUserW(uintptr_t token, const u16 *app, u16 *line, void *pa, void *ta, int inherit,
                     u32 flags, void *env, const u16 *cwd, Startup *si, Result *out) {
    uint64_t limits = 0;
    if (token && !wxe_own_primary_token(token, &limits)) return 0;
    return spawn(app, line, pa, ta, inherit, flags, env, cwd, si, out, 1, token ? &limits : NULL);
}

DISPATCH_IMPORT u32 WxeObjectInfo(uintptr_t, u32);
static u32 thread_info(uintptr_t h, u32 op) {
    if (!is_child(h)) return WxeObjectInfo(h, op);
    enter();
    Child *child = h & 1 ? lookup(h) : NULL;
    u32 tid = child ? child->tid : 0; // The first thread shares the id of its process.
    leave();
    if (!tid) SetLastError(6);
    return tid;
}
u32 WIN(GetThreadId, 4) GetThreadId(uintptr_t h) { return thread_info(h, 0); }
u32 WIN(GetProcessIdOfThread, 4) GetProcessIdOfThread(uintptr_t h) { return thread_info(h, 1); }
int WIN(GetProcessHandleCount, 8) GetProcessHandleCount(uintptr_t h, u32 *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    uintptr_t process = is_child(h) ? wxe_child_process(h, 0x1000, 0) : h;
    u32 count = process ? WxeObjectInfo(process, 2) : 0;
    if (process && process != h) dispatch_close(process);
    if (count) *out = count;
    return count != 0;
}
DISPATCH_IMPORT u32 WxeProcessQuery(uintptr_t, u32, void *);
DISPATCH_IMPORT int WxeProcessTimes(uintptr_t, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
// A kernel handle for queries, to close if it differs from `h`.
static uintptr_t kernel_process(uintptr_t h) {
    if (is_child(h)) return wxe_child_process(h, 0x1000, 0);
    if (!h) SetLastError(6);
    return h;
}
__declspec(dllexport) int IsWow64Process(uintptr_t h, int *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    uintptr_t process = kernel_process(h);
    // This library serves native processes only.
    u32 kind = process == UINTPTR_MAX ? 1 : process ? WxeProcessQuery(process, 4, NULL) : 0;
    if (process && process != h) dispatch_close(process);
    if (kind) *out = kind == 2;
    return kind != 0;
}
__declspec(dllexport) int GetProcessTimes(uintptr_t h, uint64_t *created, uint64_t *ended,
                                          uint64_t *kernel, uint64_t *user) {
    uintptr_t process = kernel_process(h);
    int ok = process && WxeProcessTimes(process, created, ended, kernel, user);
    if (process && process != h) dispatch_close(process);
    return ok;
}
#endif

typedef struct {
    u32 size, mask;
    uintptr_t owner;
    const void *verb, *file, *parameters, *directory;
    int show;
    uintptr_t instance, id_list, class_name, class_key;
    u32 hot_key;
    uintptr_t icon, process;
} ShellInfo;
_Static_assert(sizeof(ShellInfo) == (sizeof(void *) == 4 ? 60 : 112), "SHELLEXECUTEINFO");

static int shell_equal(const void *p, unsigned pos, int wide, const char *literal) {
    while (*literal) {
        u32 ch = unit(p, pos++, wide);
        if (ch >= 'A' && ch <= 'Z')
            ch += 'a' - 'A';
        if (ch != (unsigned char)*literal++)
            return 0;
    }
    return !unit(p, pos, wide);
}
static int shell_error(ShellInfo *info, u32 error, u32 legacy) {
    info->instance = legacy;
    SetLastError(error);
    return 0;
}
static int execute(ShellInfo *info, int wide) {
    if (!info || info->size != sizeof *info) {
        SetLastError(87);
        return 0;
    }
    info->process = 0;
    // Direct executable launches are synchronous up to process creation.
    // No implicit association, elevation, class activation or URL handler.
    enum { KEEP_PROCESS = 0x40, CONNECT_DRIVE = 0x80, NO_ASYNC = 0x100, EXPAND_ENV = 0x200, NO_UI = 0x400, UNICODE_INFO = 0x4000,
           NO_CONSOLE = 0x8000, ASYNC_OK = 0x100000 };
    // Shares are reached by their path and need no drive letter first.
    if (info->mask & ~(KEEP_PROCESS | CONNECT_DRIVE | NO_ASYNC | NO_UI | UNICODE_INFO | NO_CONSOLE | ASYNC_OK |
                       (wide ? EXPAND_ENV : 0)))
        return shell_error(info, 50, 31);
    if (info->verb && unit(info->verb, 0, wide) && !shell_equal(info->verb, 0, wide, "open"))
        return shell_error(info, 1155, 31);
    if (!info->file || !unit(info->file, 0, wide))
        return shell_error(info, 2, 2);
    const void *file = info->file, *dir = info->directory;
    u16 file_buf[512], dir_buf[512];
    if (info->mask & EXPAND_ENV) {
        u32 length = ExpandEnvironmentStringsW(file, file_buf, 512);
        if (!length || length > 512)
            return shell_error(info, 206, 3);
        file = file_buf;
        if (dir) {
            length = ExpandEnvironmentStringsW(dir, dir_buf, 512);
            if (!length || length > 512)
                return shell_error(info, 206, 3);
            dir = dir_buf;
        }
    }
    unsigned n = 0;
    while (n < 4096 && unit(file, n, wide))
        n++;
    if (n == 4096)
        return shell_error(info, 206, 3);
    if (n < 4 || !shell_equal(file, n - 4, wide, ".exe"))
        return shell_error(info, 1155, 31);
    Result child;
    if (!launch(file, info->parameters, dir && unit(dir, 0, wide) ? dir : NULL,
                NULL, NULL, &child, wide, 0, NULL, NULL)) {
        u32 err = GetLastError();
        return shell_error(info, err, err == 2 ? 2 : 8);
    }
    close_child(child.thread);
    if (info->mask & KEEP_PROCESS)
        info->process = child.process;
    else
        close_child(child.process);
    info->instance = 33;
    return 1;
}
int WIN(ShellExecuteExW, 4) ShellExecuteExW(ShellInfo *info) { return execute(info, 1); }
int WIN(ShellExecuteExA, 4) ShellExecuteExA(ShellInfo *info) { return execute(info, 0); }

// The legacy API returns the shell's compatibility result, never a
// process handle. Keep executable and verb checks identical to the Ex form.
static uintptr_t shell_legacy(uintptr_t owner, const void *verb, const void *file,
                              const void *args, const void *directory, int show, int wide) {
    ShellInfo info = {.size = sizeof(info), .owner = owner, .verb = verb, .file = file,
                      .parameters = args, .directory = directory, .show = show};
    execute(&info, wide);
    return info.instance;
}
uintptr_t WIN(ShellExecuteW, 24) ShellExecuteW(uintptr_t owner, const u16 *verb, const u16 *file,
                                               const u16 *args, const u16 *directory, int show) {
    return shell_legacy(owner, verb, file, args, directory, show, 1);
}
uintptr_t WIN(ShellExecuteA, 24) ShellExecuteA(uintptr_t owner, const char *verb, const char *file,
                                               const char *args, const char *directory, int show) {
    return shell_legacy(owner, verb, file, args, directory, show, 0);
}

static u32 poll(uintptr_t h, u32 *code) {
    enter();
    Child *c = lookup(h);
    u32 state = 0;
    if (c) {
        state = c->done ? 1 : WxePollChild(c->tid, &c->code, 0);
        if (state == 1)
            c->done = 1;
        if (state && code)
            *code = c->done ? c->code : 259;
    }
    leave();
    if (!state)
        SetLastError(6);
    return state;
}
#ifdef _M_IX86
u32 WIN(GetProcessId, 4) GetProcessId(u32 h) {
    if (h == UINT32_MAX)
        return GetCurrentProcessId();
    if ((h >> 24) == 0x52)
        return wxe_call(0x2dd, h, 0, 0, 0);
#else
DISPATCH_IMPORT u32 WxeNativeProcessId(uintptr_t);
__declspec(dllexport) u32 WxeProcessId(uintptr_t h) {
    // OpenProcess and pseudo-handles keep the kernel's access checks.
    // Only the owner of the launch table can resolve a child slot.
    if ((h & ~DISPATCH_ID_MASK) != DISPATCH_CHILD)
        return WxeNativeProcessId(h);
#endif
    if (h & 1) {
        SetLastError(6);
        return 0;
    }
    enter();
    Child *child = lookup(h);
    u32 pid = child ? child->tid : 0;
    leave();
    return pid;
}
int WIN(GetExitCodeProcess, 8) GetExitCodeProcess(uintptr_t h, u32 *out) {
    if (out && h == UINTPTR_MAX) {
        *out = 259; // STILL_ACTIVE: a self query is necessarily live.
        return 1;
    }
#ifdef _M_IX86
    if (out && (h >> 24) == 0x52)
        return wxe_call(0x2dd, h, 2, U(out), 0);
#else
    if (out && (h & ~DISPATCH_ID_MASK) != DISPATCH_CHILD)
        return WxeNativeExitCode(h, out);
#endif
    if (!out || (h & 1)) {
        SetLastError(!out ? 87 : 6);
        return 0;
    }
    return poll(h, out) != 0;
}
u32 WIN(WaitForInputIdle, 8) WaitForInputIdle(uintptr_t h, u32 ms) {
    u32 start = GetTickCount();
    for (;;) {
        enter();
        Child *c = (h & 1) ? NULL : lookup(h);
        u32 state = !c ? 0 : c->done ? 1 : WxePollIdle(c->tid, &c->code);
        if (state == 1)
            c->done = 1; // Preserve exit status for GetExitCodeProcess.
        leave();
        if (state == 3)
            return 0;
        if (state != 2) {
            SetLastError(state == 1 ? 1067 : 6);
            return UINT32_MAX;
        }
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        Sleep(1);
    }
}
u32 wait_child(uintptr_t h, u32 ms) {
    u32 start = GetTickCount();
    for (;;) {
        u32 state = poll(h, NULL);
        if (!state)
            return UINT32_MAX;
        if (state == 1)
            return 0;
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        Sleep(1);
    }
}
int close_child(uintptr_t h) {
    enter();
    Child *c = lookup(h);
    if (!c) {
        leave();
        return 0;
    }
    c->open &= ~reference(c, h);
    if (!c->open && !c->done)
        WxePollChild(c->tid, NULL, 1);
#ifdef _WIN64
    uintptr_t own = c->open ? 0 : c->own;
    if (own) c->own = 0;
    leave();
    if (own) dispatch_close(own);
#else
    leave();
#endif
    return 1;
}

// WXE has one application shutdown level. Its supervisor never displays
// a retry prompt, so SHUTDOWN_NORETRY can be honored at this level. Keep
// that preference process-local and never promise a different exit order.
static u32 shutdown_flags;
int WIN(SetProcessShutdownParameters, 8) SetProcessShutdownParameters(u32 level, u32 flags) {
    if (level < 0x100 || level > 0x3ff || flags > 1) {
        SetLastError(87);
        return 0;
    }
    if (level != 0x280) {
        SetLastError(50);
        return 0;
    }
    __atomic_store_n(&shutdown_flags, flags, __ATOMIC_RELEASE);
    return 1;
}

int WIN(GetProcessShutdownParameters, 8) GetProcessShutdownParameters(u32 *level, u32 *flags) {
    if (!level || !flags) {
        SetLastError(87);
        return 0;
    }
    *level = 0x280;
    *flags = __atomic_load_n(&shutdown_flags, __ATOMIC_ACQUIRE);
    return 1;
}

#ifdef _M_IX86
int WIN(SetPriorityClass, 8) SetPriorityClass(uintptr_t handle, u32 priority) {
    if (handle != UINTPTR_MAX) {
        SetLastError(6);
        return 0;
    }
    if (priority != 0x20 && priority != 0x8000) {
        SetLastError(priority == 0x40 || priority == 0x80 || priority == 0x100 ||
                     priority == 0x4000 ? 50 : 87);
        return 0;
    }
    if (wxe_call(0x2a0, 0, 0, 3, priority) != 1) {
        SetLastError(50);
        return 0;
    }
    return 1;
}
#endif

// A process handle retains its original class after the child exits.
// For the current process query its actual class, independent of any
// relative priority applied to the calling thread.
u32 WIN(GetPriorityClass, 4) GetPriorityClass(uintptr_t handle) {
    if (handle == UINTPTR_MAX)
        return WxePollChild(0, NULL, 2) == 0x8000 ? 0x8000 : 0x20;
    enter();
    Child *child = (handle & 1) ? NULL : lookup(handle);
    u32 priority = child ? child->priority : 0;
    leave();
    if (!priority) SetLastError(6);
    return priority;
}

// ExitProcess closes the caller's remaining handles. Release owned child
// processes through the same nonblocking operation as the final CloseHandle.
// No shared-address-space worker is represented here. Explicit termination
// by the anyOS supervisor continues to use the kernel's cascade path.
void release_children(void) {
    enter();
#ifdef _WIN64
    for (unsigned i = 0; i < JOB_COUNT; ++i)
        if (jobs[i].flags & KILL_ON_CLOSE) terminate_members(jobs[i].handle, 0);
#endif
    for (unsigned i = 0; i < COUNT; ++i) {
        Child *c = &children[i];
        if (c->open && c->open != 4 && !c->done) {
            WxePollChild(c->tid, NULL, 1);
            c->open = 0;
        }
    }
    leave();
}

#ifndef _M_IX86
// DLL clients use this during final object release to decide whether
// blocking on worker threads is still safe. Thread exits leave it clear.
static unsigned char process_shutdown;
__declspec(dllexport) unsigned char RtlDllShutdownInProgress(void) {
    return __atomic_load_n(&process_shutdown, __ATOMIC_ACQUIRE);
}
DISPATCH_IMPORT __declspec(noreturn) void WxeExitProcess(u32);
DISPATCH_IMPORT u32 NtTerminateProcess(uintptr_t, u32);
#else
static __declspec(noreturn) void WxeExitProcess(u32 code) {
    wxe_call(1, 0, code, 0, 0);
    __builtin_trap();
}
static int WxeTerminateChild(u32 tid, u32 code) { return (int)wxe_call(0x30c, tid, code, 0, 0); }
#endif
// Forced termination does not run process detach handlers. Only the
// current-process pseudo handle and this launcher's live process slots
// qualify. The scheduler rechecks ownership before retiring a child.
int WIN(TerminateProcess, 8) TerminateProcess(uintptr_t process, u32 code) {
    if (process == UINTPTR_MAX)
        WxeExitProcess(code);
#ifdef _WIN64
    if (process && !is_child(process)) {
        u32 status = NtTerminateProcess(process, code);
        if (status) SetLastError(status == 0xc0000008u ? 6 : 5);
        return !status;
    }
#endif
    if ((process & ~DISPATCH_ID_MASK) != DISPATCH_CHILD || (process & 1)) {
        SetLastError(process ? 6 : 87);
        return 0;
    }
    enter();
    Child *child = lookup(process);
    if (!child) {
        leave();
        return 0;
    }
    if (!child->done && WxePollChild(child->tid, &child->code, 0) == 1)
        child->done = 1;
    int ok = !child->done && WxeTerminateChild(child->tid, code) == 1;
    leave();
    if (!ok)
        SetLastError(5);
    return ok;
}
#ifndef _M_IX86
__declspec(dllexport) __declspec(noreturn) void WxeDispatchExit(u32 code) {
    __atomic_store_n(&process_shutdown, 1, __ATOMIC_RELEASE);
    release_children();
    WxeExitProcess(code);
}
#endif
