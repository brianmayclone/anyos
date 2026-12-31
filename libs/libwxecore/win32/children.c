// SPDX-License-Identifier: MIT
// The initial thread and process have independent handles but one lifetime.
// Only the native loader can create the child. PE32 stands for both with a
// record of this module and caches the exit code while either handle survives.
// PE32+ returns the kernel's process handle, which other processes can take
// over. There a record only serves the first thread and the job.
#include "dispatcher.h"
#include "pseudo_console.h"

#ifdef _M_IX86
#define WxeSpawnChild(app, args, wide, fds) wxe_call(0x29f, U(app), U(args), wide, U(fds))
#define WxePollIdle(tid, code) wxe_call(0x2db, tid, U(code), 0, 0)
#define WxePollChild(tid, code, detach) wxe_call(0x2a0, tid, U(code), detach, 0)
#else
DISPATCH_IMPORT uint64_t WxeSpawnChild(const void *, const void *, int, const void *);
DISPATCH_IMPORT u32 WxePollIdle(uintptr_t, u32 *, u32);
DISPATCH_IMPORT u32 WxePollChild(u32, u32 *, u32);
DISPATCH_IMPORT const uint8_t *RtlGetCurrentPeb(void);
#endif
DISPATCH_IMPORT u32 __stdcall GetCurrentProcessId(void);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
#ifndef _M_IX86
#include "loader_lock.h"
#ifdef _WIN64
#include "debugging64.h"
#include "error_report.h"
#endif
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
    uintptr_t copies[16];
#ifdef _WIN64
    uintptr_t job;
    uintptr_t own; // handle of this record, keeps the process known after its end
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
    for (unsigned i = 0; i < 16; ++i)
        if ((c->open & (16u << i)) && c->copies[i] == h)
            return 16u << i;
    return 0;
}
static Child *lookup(uintptr_t h) {
    Child *c = children + ((h >> 1) & (COUNT - 1));
    if (reference(c, h))
        return c;
    SetLastError(6);
    return NULL;
}

static int is_child(uintptr_t h) { return (h & ~DISPATCH_ID_MASK) == DISPATCH_CHILD; }
// A copy for this process with the same rights. It stands for the same child and
// has a lifetime of its own.
int wxe_duplicate_child(uintptr_t src, uintptr_t object, uintptr_t dst, uintptr_t *out, int inherit, u32 flags) {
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
#ifdef _WIN64
DISPATCH_IMPORT int WxeNativeDuplicate(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
DISPATCH_IMPORT uintptr_t OpenProcess(u32, int, u32);
DISPATCH_IMPORT u32 WxeNativeProcessId(uintptr_t);
DISPATCH_IMPORT int WxeNativeExitCode(uintptr_t, u32 *);
int wxe_is_child(uintptr_t h) { return is_child(h); }
// The process of a first thread. The handle stays valid after its end.
uintptr_t wxe_child_owner(uintptr_t thread, u32 access) {
    enter();
    Child *child = lookup(thread);
    uintptr_t process = 0;
    if (child && !(child->own && WxeNativeDuplicate(UINTPTR_MAX, child->own, UINTPTR_MAX, &process, access, 0, 0)))
        process = OpenProcess(access, 0, child->tid);
    u32 error = !child ? 6 : GetLastError();
    leave();
    if (!process) SetLastError(error);
    return process;
}
__declspec(dllexport) int WxeDispatchDuplicate(uintptr_t src, uintptr_t object, uintptr_t dst,
                                              uintptr_t *out, u32 access, int inherit, u32 flags) {
    // Without a target process, DUPLICATE_CLOSE_SOURCE only closes the handle.
    if (src == UINTPTR_MAX && !dst && (flags & 1)) return CloseHandle(object);
    if ((object & ~DISPATCH_ID_MASK) == DISPATCH_TOKEN && src == UINTPTR_MAX)
        return wxe_duplicate_token(src, object, dst, out, access, inherit, flags);
    if (!is_child(object))
        return WxeNativeDuplicate(src, object, dst, out, access, inherit, flags);
    return wxe_duplicate_child(src, object, dst, out, inherit, flags);
}
#endif

static int has_process_handle(Child *c) {
#ifdef _WIN64
    return c->open != 0;
#else
    for (unsigned i = 0; i < 16; ++i)
        if ((c->open & (16u << i)) && !(c->copies[i] & 1)) return 1;
    return c->open & 1;
#endif
}

#ifdef _WIN64
// Whether the process of a record has ended. It may no longer be a child.
static int ended(Child *c) {
    if (c->done) return 1;
    if (!c->own) return c->done = WxePollChild(c->tid, &c->code, 0) == 1;
    if (dispatch_wait(c->own, 0)) return 0;
    WxeNativeExitCode(c->own, &c->code);
    return c->done = 1;
}
#endif

// The user of a process and its session, for a handle that may query it.
#ifdef _M_IX86
extern u32 __stdcall OpenProcess(u32, int, u32);
int wxe_process_owner(uintptr_t process, u32 *out) { return wxe_call(0x2dd, process, 3, U(out), 0); }
#else
DISPATCH_IMPORT int WxeProcessPrincipal(uintptr_t, u32 *);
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

#ifdef _WIN64
#include "jobs.h"
#endif

#ifndef _M_IX86
DISPATCH_IMPORT void GetStartupInfoW(void *);
#endif
static u32 unit(const void *p, unsigned pos, int wide) {
    return wide ? ((const u16 *)p)[pos] : ((const uint8_t *)p)[pos];
}
DISPATCH_IMPORT u32 __stdcall GetFileAttributesA(const char *);
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
DISPATCH_IMPORT u32 __stdcall SearchPathA(const char *, const char *, const char *, u32, char *, char **);
DISPATCH_IMPORT u32 __stdcall SearchPathW(const u16 *, const u16 *, const u16 *, u32, u16 *, u16 **);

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

// A command without a directory is looked up beside the program, in the
// system directories, the current directory and PATH, with .exe as default.
// An unknown name stays as it is and fails in the loader.
static void find_image(u16 name[512], int wide) {
    unsigned n = 0;
    for (; unit(name, n, wide); ++n)
        if (unit(name, n, wide) == '\\' || unit(name, n, wide) == '/' || unit(name, n, wide) == ':')
            return;
    u16 full[512];
    u32 size = !n ? 0 : wide ? SearchPathW(NULL, name, L".exe", 512, full, NULL)
                             : SearchPathA(NULL, (const char *)name, ".exe", 512, (char *)full, NULL);
    if (size && size < 512)
        for (u32 i = 0; i < (size + 1) * (wide ? 2 : 1); ++i)
            ((uint8_t *)name)[i] = ((const uint8_t *)full)[i];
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
    u32 mitigations, require_no_shadow_stack;
    u32 single; // attributes that are one number, by bit
    u32 childless;
    uintptr_t job;
    u32 console;
} StartupAttributes;
#ifdef _WIN64
u32 ResumeThread(uintptr_t);
enum { STARTUP_MAGIC = 0x57584541 };
DISPATCH_IMPORT uint64_t WxeRestrict(u32, uintptr_t, uint64_t);
static int used(const StartupAttributes *list) {
    return (list->handles != NULL) + list->mitigations + (list->job != 0) + (list->console != 0) + (list->single >> 14 & 1) +
           (list->single >> 15 & 1) + (list->single >> 18 & 1) + (list->single >> 26 & 1);
}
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
    *list = (StartupAttributes){.magic = STARTUP_MAGIC, .capacity = count};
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
        if (bytes != sizeof(uint64_t) && bytes != 2 * sizeof(uint64_t)) {
            SetLastError(87);
            return 0;
        }
        // Accept only what holds anyway, see loader_lock.h.
        const uint64_t *policy = value;
        if ((policy[0] & ~wxe_mitigation_options[0]) ||
            (bytes > 8 && (policy[1] & ~wxe_mitigation_options[1]))) {
            SetLastError(50);
            return 0;
        }
        if (list->mitigations) {
            SetLastError(698);
            return 0;
        }
        if (list->capacity <= (u32)used(list)) {
            SetLastError(87);
            return 0;
        }
        list->mitigations = 1;
        // The native loader confirms this one without changes.
        list->require_no_shadow_stack = bytes > 8 && policy[1];
        return 1;
    }
    if (key == 0x2000d) { // PROC_THREAD_ATTRIBUTE_JOB_LIST
        if (!bytes || bytes % sizeof(uintptr_t)) {
            SetLastError(87);
            return 0;
        }
        if (list->job || list->capacity <= (u32)used(list)) {
            SetLastError(list->job ? 698 : 87);
            return 0;
        }
        if (bytes != sizeof(uintptr_t)) { // Jobs do not nest here.
            SetLastError(50);
            return 0;
        }
        list->job = *(const uintptr_t *)value;
        if (list->job) return 1;
        SetLastError(6);
        return 0;
    }
    if (key == 0x2000e || key == 0x2000f || key == 0x20012 || key == 0x2001a) {
        // CHILD_PROCESS_POLICY: 1 restricted, 2 override of an inherited one.
        // ALL_APPLICATION_PACKAGES_POLICY and DESKTOP_APP_POLICY only concern
        // app containers and packaged programs. No process here is either.
        // COMPONENT_FILTER takes transactions away, which nobody has here.
        u32 allowed = key == 0x2000e ? 3 : key == 0x20012 ? 7 : 1, bit = 1u << (key & 31);
        if (bytes != sizeof(u32) || (*(const u32 *)value & ~allowed)) {
            SetLastError(87);
            return 0;
        }
        if ((list->single & bit) || list->capacity <= (u32)used(list)) {
            SetLastError((list->single & bit) ? 698 : 87);
            return 0;
        }
        list->single |= bit;
        if (key == 0x2000e) list->childless = *(const u32 *)value & 1;
        return 1;
    }
#ifdef _WIN64
    if (key == 0x20016) { // PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, the value is the HPCON itself
        if (bytes != sizeof(uintptr_t) || list->console || list->capacity <= (u32)used(list)) {
            SetLastError(list->console ? 698 : 87);
            return 0;
        }
        // Keep the ID even if the caller closes and reuses the handle.
        list->console = wxe_pseudo_id(value);
        if (!list->console) {
            SetLastError(6);
            return 0;
        }
        return 1;
    }
#endif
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
    if (list->capacity <= (u32)used(list)) {
        SetLastError(87);
        return 0;
    }
    list->handles = value;
    list->count = bytes / sizeof(uintptr_t);
    return 1;
}
#endif

static int launch(const void *app, const void *tail, const void *exact, const void *cwd, const u32 *streams,
                  const void *environment, Result *out, int wide, u32 flags,
                  const StartupAttributes *attributes, const uint64_t *limits, u32 show);
static u32 priority_class(uintptr_t handle, u32 wanted);
// Only for launch(): start what an administrator has just agreed to.
static const u32 BY_ADMINISTRATOR = 0x80000000u;
static uint64_t start_approved(void);
enum {
    NORMAL_CLASS = 0x20,
    IDLE_CLASS = 0x40,
    BELOW_CLASS = 0x4000,
    ABOVE_CLASS = 0x8000,
    PRIORITY_CLASSES = NORMAL_CLASS | IDLE_CLASS | BELOW_CLASS | ABOVE_CLASS,
};
// Attributes that ask for nothing beyond the default: no access list and a
// handle that is not inherited. As in Windows the length does not matter.
static int default_security(const void *attributes) {
    const struct { u32 length; const void *descriptor; int inherit; } *a = attributes;
    return !a || (!a->descriptor && !a->inherit);
}
#ifdef _WIN64
static int protectable(const void *app, int wide) {
    u16 name[512];
    if (wide) return wxe_protected_file(app);
    return MultiByteToWideChar(0, 0, app, -1, name, 512) && wxe_protected_file(name);
}
#endif
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
// Windows starts cmd.exe for a batch file: /c ""file" arguments". The path
// keeps its quotes, so nothing in it can become a command.
static int batch_file(const void *app, int wide) {
    u32 n = 0;
    while (n < 512 && unit(app, n, wide)) ++n;
    if (n < 5 || n == 512 || unit(app, n - 4, wide) != '.') return 0;
    u32 kind = (unit(app, n - 3, wide) | 32) << 16 | (unit(app, n - 2, wide) | 32) << 8 | (unit(app, n - 1, wide) | 32);
    return kind == ('b' << 16 | 'a' << 8 | 't') || kind == ('c' << 16 | 'm' << 8 | 'd');
}
static void *batch_line(const void *app, const void *tail, int wide) {
    u32 a = 0, t = 0, n = 0;
    while (unit(app, a, wide)) ++a;
    while (tail && unit(tail, t, wide)) ++t;
    uint8_t *out = HeapAlloc(GetProcessHeap(), 0, (a + t + 9) * 2);
    if (!out) return NULL;
#define PUT(c) (wide ? (void)(((u16 *)out)[n++] = (u16)(c)) : (void)(out[n++] = (uint8_t)(c)))
    for (const char *p = "/c \"\""; *p; ++p) PUT(*p);
    for (u32 i = 0; i < a; ++i) PUT(unit(app, i, wide));
    PUT('"');
    if (t) PUT(' ');
    for (u32 i = 0; i < t; ++i) PUT(unit(tail, i, wide));
    PUT('"');
    PUT(0);
#undef PUT
    return out;
}
int WIN(GetHandleInformation, 8) GetHandleInformation(uintptr_t, u32 *);
// Whether a child that inherits handles gets this one.
static int inheritable(uintptr_t handle) {
    u32 flags;
    return GetHandleInformation(handle, &flags) && (flags & 1);
}
static int spawn(const void *app, const void *line, void *pa, void *ta, int inherit, u32 flags,
                 const void *env, const void *cwd, const Startup *startup, Result *out, int wide,
                 const uint64_t *limits) {
    if (!startup || startup->size < sizeof(*startup) || !out || (!app && !line)) {
        SetLastError(87);
        return 0;
    }
    // WXE never starts a busy cursor, matching STARTF_FORCEOFFFEEDBACK.
    const u32 use_show = 0x1, no_feedback = 0x80, use_std = 0x100;
    const u32 unicode_environment = 0x400;
    const u32 detached = 8, new_console = 16; // DETACHED_PROCESS, CREATE_NEW_CONSOLE
    const u32 new_group = 0x200; // CREATE_NEW_PROCESS_GROUP
    const u32 suspended = 4;
    u32 allowed = 0x08000000u | PRIORITY_CLASSES | unicode_environment | detached | new_console | new_group | suspended;
    const StartupAttributes *attributes = NULL;
#ifdef _WIN64
    const u32 protected = 0x40000; // CREATE_PROTECTED_PROCESS
    allowed |= 0x80000 | protected; // EXTENDED_STARTUPINFO_PRESENT
    // DEBUG_ONLY_THIS_PROCESS. Children of a debugged process are not followed.
    if (flags & 2) allowed |= 3;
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
    u32 class = flags & PRIORITY_CLASSES;
    if ((class & (class - 1)) || (flags & (detached | new_console)) == (detached | new_console)) {
        SetLastError(87);
        return 0;
    }
    // A fresh process already initializes its error mode to zero.
    allowed |= 0x04000000u; // CREATE_DEFAULT_ERROR_MODE
    if (!default_security(pa) || !default_security(ta) || (flags & ~allowed) || (env && !(flags & unicode_environment)) ||
        (startup->flags & ~(use_show | no_feedback | use_std))) {
#ifdef _WIN64
        wxe_report_values("CreateProcess refuses", 4, (const u32[]){flags & ~allowed, startup->flags,
                          !default_security(pa) || !default_security(ta), env && !(flags & unicode_environment)});
#endif
        SetLastError(50);
        return 0;
    }
    u16 name[512];
    const void *tail = NULL;
    if (!wxe_split_executable(line, wide, name, &tail))
        return 0;
    // The new program sees this line as it is, except for a path with spaces
    // that had no quotes. It gets them, as in Windows.
    const void *exact = line && unit(line, 0, wide) ? line : NULL;
    if (!app) {
        const void *rest = tail;
        if (tail)
            absolute_image(line, wide, name, &tail);
        if (tail != rest) exact = NULL;
        find_image(name, wide);
        app = name;
    }
    if (!app || !unit(app, 0, wide)) {
        SetLastError(87);
        return 0;
    }
#ifdef _WIN64
    if (flags & protected && !protectable(app, wide)) {
        SetLastError(577); // ERROR_INVALID_IMAGE_HASH
        return 0;
    }
#endif
    void *batch = NULL;
    if (batch_file(app, wide)) {
        if (!(batch = batch_line(app, tail, wide))) {
            SetLastError(8);
            return 0;
        }
        app = wide ? (const void *)u"C:\\Windows\\System32\\cmd.exe" : (const void *)"C:\\Windows\\System32\\cmd.exe";
        tail = batch;
    }
    u32 streams[3] = {0, 1, 2};
    // A stream that the child cannot use, because it is invalid or not
    // inherited, becomes the null device. Its slot must not stay free for a
    // file that the child opens later.
    static const struct { u32 length; const void *descriptor; int inherit; } inherited = {sizeof inherited, NULL, 1};
    uintptr_t null = 0;
    StartupAttributes only = {0};
    if ((startup->flags & use_std) || (flags & detached) || inherit) {
        for (u32 i = 0; i < 3; ++i) {
            uintptr_t value = startup->flags & use_std ? startup->standard[i] : (uintptr_t)-10 - i;
            // GetStartupInfoW uses slots 0..2 on PE32 and console pseudo-
            // handles on Win64. Neither needs descriptor inheritance when
            // unchanged. Never pass a redirected handle without inheritance.
#ifdef _M_IX86
            uintptr_t standard = i;
#else
            uintptr_t standard = (uintptr_t)-10 - i;
#endif
            int console = value >= (uintptr_t)-12 && value <= (uintptr_t)-10;
#ifdef _M_IX86
            console |= value < 3;
#endif
            // A detached process has no console to use.
            if (value == UINTPTR_MAX || (console && (flags & detached)) || (sizeof value == 8 && !value) || (!inherit && value != standard)) {
                if (!null) null = CreateFileW(u"NUL", 0xc0000000u, 3, &inherited, 3, 0, 0);
                if (null == UINTPTR_MAX) return HeapFree(GetProcessHeap(), 0, batch), 0;
                value = null;
            }
            // Win64 GetStdHandle returns sign-extended console constants.
            if (value >= (uintptr_t)-12 && value <= (uintptr_t)-10)
                value = (uintptr_t)-10 - value;
            if (value > UINT32_MAX) {
                if (null) CloseHandle(null);
                SetLastError(6);
                HeapFree(GetProcessHeap(), 0, batch);
                return 0;
            }
            // A program without a console may have closed its own streams.
            if (inherit && (!null || value != null) && !(attributes && attributes->handles) && !inheritable(value)) {
                if (!null) null = CreateFileW(u"NUL", 0xc0000000u, 3, &inherited, 3, 0, 0);
                if (null == UINTPTR_MAX) return HeapFree(GetProcessHeap(), 0, batch), 0;
                value = null;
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
                HeapFree(GetProcessHeap(), 0, batch);
                return 0;
            }
            for (; count < only.count; ++count) handles[count] = only.handles[count];
            handles[count++] = null;
            only.handles = (const void *)handles;
            only.count = count;
            attributes = &only;
        }
    }
    // Bit 14 asks for the console, bit 15 keeps the redirected streams.
    u32 console = flags & new_console ? startup->flags & use_std ? 0xc000 : 0x4000 : 0;
    int started = launch(app, tail, batch ? NULL : exact, cwd, inherit || null ? streams : NULL, env, out, wide, flags, attributes, limits,
                         console | (startup->flags & use_show ? 512 | (startup->show & 15u) << 10 : 0));
    if (batch) {
        u32 error = GetLastError();
        HeapFree(GetProcessHeap(), 0, batch);
        SetLastError(error);
    }
    if (null) {
        u32 error = started ? 0 : GetLastError();
        CloseHandle(null);
        if (error) SetLastError(error);
    }
    return started;
}
#ifdef _M_IX86
// A 32-bit program that starts something from System32 gets the 32-bit
// version from SysWOW64, if there is one. Both names have the same length.
static const void *redirect_system(const void *app, int wide, u16 *copy, u32 cap) {
    static const char from[] = ":\\windows\\system32\\", to[] = "SysWOW64";
    u32 n = 0;
    for (; n < cap && unit(app, n, wide); ++n) {
        u16 c = unit(app, n, wide);
        if (n && n < sizeof from) {
            u16 low = c >= 'A' && c <= 'Z' ? c + 32 : c == '/' ? '\\' : c;
            if (low != (u16)from[n - 1]) return app;
        }
        if (n >= 11 && n < 19) c = to[n - 11];
        if (wide) copy[n] = c;
        else ((char *)copy)[n] = (char)c;
    }
    if (n == cap || n <= sizeof from) return app;
    if (wide) copy[n] = 0;
    else ((char *)copy)[n] = 0;
    u32 attributes = wide ? GetFileAttributesW(copy) : GetFileAttributesA((char *)copy);
    return attributes == UINT32_MAX || (attributes & 16) ? app : copy;
}
#endif
static int launch(const void *app, const void *tail, const void *exact, const void *cwd, const u32 *streams,
                  const void *environment, Result *out, int wide, u32 flags,
                  const StartupAttributes *attributes, const uint64_t *limits, u32 show) {
    // Without a class the child gets NORMAL, or a lower one of its creator.
    u32 class = flags & PRIORITY_CLASSES;
    u32 choice = class == IDLE_CLASS ? 1u << 16 : class == BELOW_CLASS ? 2u << 16
               : class == NORMAL_CLASS ? 3u << 16 : class ? 8 : 0;
    if (!class) {
        class = priority_class(UINTPTR_MAX, 0);
        if (class != IDLE_CLASS && class != BELOW_CLASS) class = NORMAL_CLASS;
    }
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
    uint64_t options[8] = {(uintptr_t)streams, (uintptr_t)cwd, (uintptr_t)environment,
                           attributes ? (uintptr_t)attributes->handles : 0,
                           attributes ? attributes->count : 0, limits ? *limits : 0,
                           (uintptr_t)exact};
    u32 mode = wide | (cwd ? 2 : 0) | (environment ? 4 : 0) | choice | show;
    if (options[3])
        mode |= 16;
    if (attributes && attributes->require_no_shadow_stack)
        mode |= 32;
#ifdef _WIN64
    uintptr_t job = attributes ? attributes->job : 0;
    int prepare = job || (attributes && attributes->childless) || (flags & (2 | 0x40000));
    if (prepare) mode |= 128;
    if (limits) mode |= 256;
    mode |= 64; // the result also carries a kernel handle
#endif
    if (flags & 4) mode |= 128; // CREATE_SUSPENDED
    if (flags & 0x200) mode |= 0x40000; // CREATE_NEW_PROCESS_GROUP
    if (exact) mode |= 0x80000;
#ifdef _M_IX86
    u16 system[512];
    app = redirect_system(app, wide, system, 512);
#endif
#ifdef _WIN64
    if (attributes && attributes->console) {
        // Bit 15 alone. A window of its own is not wanted then.
        mode = (mode & ~0xc000u) | 0x8000;
        options[7] = attributes->console;
    }
#endif
    SetLastError(0);
    int has_options = (mode & (22 | 256 | 0x80000)) || (mode & 0xc000) == 0x8000;
    uint64_t spawned = flags & BY_ADMINISTRATOR ? start_approved()
        : WxeSpawnChild(app, tail, mode, has_options ? (const void *)options : streams);
    u32 tid = (u32)spawned, refused = GetLastError();
    enter();
    if (!tid) {
        child->open = 0;
        leave();
        SetLastError(refused == 367 || refused == 1816 || refused == 740 || flags & BY_ADMINISTRATOR ? refused : 2);
        return 0;
    }
    uintptr_t handle = DISPATCH_CHILD | ((++generation << 7) & DISPATCH_ID_MASK) | (slot << 1);
#ifdef _WIN64
    *child = (Child){handle, tid, 2, 0, 0, class};
    uintptr_t thread = handle + 1;
    handle = spawned >> 32;
    int known = handle && WxeNativeDuplicate(UINTPTR_MAX, handle, UINTPTR_MAX, &child->own, 0, 0, 2);
#else
    *child = (Child){.handle = handle, .tid = tid, .open = 3, .priority = class};
    uintptr_t thread = handle + 1;
#endif
    leave();
    *out = (Result){handle, thread, tid, tid};
#ifdef _WIN64
    // The process joins its job before it runs.
    if (!known || (job && !AssignProcessToJobObject(job, handle)) ||
        (attributes && attributes->childless && !WxeRestrict(6, handle, 0x200)) ||
        ((flags & 2) && !wxe_debug_child(handle)) ||
        // Last, as it leaves the creator few rights as well.
        ((flags & 0x40000) && !WxeRestrict(20, handle, 0))) {
        u32 error = GetLastError();
        WxeTerminateChild(tid, error);
        dispatch_close(thread);
        dispatch_close(handle);
        *out = (Result){0};
        SetLastError(error);
        return 0;
    }
    if (prepare && !(flags & 4)) ResumeThread(thread);
#endif
    return 1;
}
// The first show of a main window follows the creator of the process, and so
// does SW_SHOWDEFAULT later on.
int wxe_startup_show(u32 style, int mode) {
    static uint8_t used;
    if (mode != 1 && mode != 5 && mode != 10) return mode;
#ifdef _M_IX86
    u32 state = wxe_call(0x220, 0, 0, 0, 0);
    int show = state ? (int)(state & 255) : -1;
#else
    struct { u32 size, more[14], flags; u16 show, rest[19]; } info;
    GetStartupInfoW(&info);
    int show = info.flags & 1 ? info.show : -1;
#endif
    // An overlapped window, or a popup with a title bar
    int main = !(style & 0x40000000u) && (!(style & 0x80000000u) || (style & 0xc00000u) == 0xc00000u);
    if (show < 0 || show == 10) return mode;
    if (main && !__atomic_test_and_set(&used, __ATOMIC_RELAXED)) return show;
    return mode == 10 ? show : mode;
}

int WIN(CreateProcessW, 40) CreateProcessW(const u16 *app, u16 *line, void *pa, void *ta, int inherit,
                                           u32 flags, void *env, const u16 *cwd, Startup *si, Result *out) {
    return spawn(app, line, pa, ta, inherit, flags, env, cwd, si, out, 1, NULL);
}
int WIN(CreateProcessA, 40) CreateProcessA(const char *app, char *line, void *pa, void *ta, int inherit,
                                           u32 flags, void *env, const char *cwd, Startup *si, Result *out) {
    return spawn(app, line, pa, ta, inherit, flags, env, cwd, si, out, 0, NULL);
}

#ifdef _M_IX86
// The window state is a wish. Programs open their windows normally.
u32 WIN(WinExec, 8) WinExec(const char *line, u32 show) {
    (void)show;
    Startup startup = {.size = sizeof startup};
    Result result;
    if (!line || !CreateProcessA(NULL, (char *)line, NULL, NULL, 0, 0, NULL, NULL, &startup, &result)) {
        u32 error = line ? GetLastError() : 2;
        return error < 32 ? error : 2; // ERROR_FILE_NOT_FOUND
    }
    CloseHandle(result.thread);
    CloseHandle(result.process);
    return 33;
}
// The number of the first thread of a child. Zero is a handle of another kind,
// UINT32_MAX one that is not valid.
u32 wxe_child_thread(u32 h) {
    if (!is_child(h)) return 0;
    enter();
    Child *child = h & 1 ? lookup(h) : NULL;
    u32 tid = child ? child->tid : UINT32_MAX;
    leave();
    if (!child) SetLastError(6);
    return tid;
}
#endif

// Processes always run as their creator. A token of another user is refused,
// a restricted one limits the new process.
int wxe_own_primary_token(uintptr_t token, uint64_t *limits);
int WIN(CreateProcessAsUserW, 44)
CreateProcessAsUserW(uintptr_t token, const u16 *app, u16 *line, void *pa, void *ta, int inherit,
                     u32 flags, void *env, const u16 *cwd, Startup *si, Result *out) {
    uint64_t limits = 0;
    if (token && !wxe_own_primary_token(token, &limits)) return 0;
    return spawn(app, line, pa, ta, inherit, flags, env, cwd, si, out, 1, sizeof(void *) == 8 && token ? &limits : NULL);
}

#ifdef _WIN64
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
// The thread of this process that takes user APCs through a handle, or 0.
u32 wxe_apc_thread(uintptr_t h) {
    if (!is_child(h)) return WxeObjectInfo(h, 7);
    if (thread_info(h, 0)) SetLastError(5); // It belongs to another process.
    return 0;
}
int WIN(GetProcessHandleCount, 8) GetProcessHandleCount(uintptr_t h, u32 *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    u32 count = WxeObjectInfo(h, 2);
    if (count) *out = count;
    return count != 0;
}
DISPATCH_IMPORT u32 WxeProcessQuery(uintptr_t, u32, void *);
DISPATCH_IMPORT int WxeProcessTimes(uintptr_t, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
__declspec(dllexport) int IsWow64Process(uintptr_t h, int *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    // This library serves native processes only.
    u32 kind = h == UINTPTR_MAX ? 1 : WxeProcessQuery(h, 4, NULL);
    if (kind) *out = kind == 2;
    return kind != 0;
}
__declspec(dllexport) int GetProcessTimes(uintptr_t h, uint64_t *created, uint64_t *ended,
                                          uint64_t *kernel, uint64_t *user) {
    return WxeProcessTimes(h, created, ended, kernel, user);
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
// "runas" starts a program with the rights of an administrator. A process
// that has them already starts it directly, as on Windows. For any other one
// somebody is asked, see elevate.h.
int __stdcall OpenProcessToken(uintptr_t, u32, uintptr_t *);
int __stdcall GetTokenInformation(uintptr_t, u32, void *, u32, u32 *);
static int elevated(void) {
    uintptr_t token;
    u32 state = 0, used;
    if (!OpenProcessToken(UINTPTR_MAX, 8, &token)) return 0;
    int ok = GetTokenInformation(token, 20, &state, sizeof state, &used); // TokenElevation
    dispatch_close(token);
    return ok && state;
}
static int shell_error(ShellInfo *info, u32 error, u32 legacy) {
    info->instance = legacy;
    SetLastError(error);
    return 0;
}
#ifdef _M_IX86
#define WxeOpenPage(what, file) wxe_call(0x320, (u32)(what), file, 0, 0)
#else
DISPATCH_IMPORT u32 WxeOpenPage(const void *, uintptr_t file);
#endif
// A web address goes to the browser of the desktop. Not an address: -1.
int __stdcall SHGetPathFromIDListW(uintptr_t, u16 *);
int __stdcall SHGetPathFromIDListA(uintptr_t, char *);
static int open_page(const void *file, unsigned n, int wide) {
    char url[240];
    unsigned colon = 0;
    while (colon < 5 && colon < n && unit(file, colon, wide) != ':') colon++;
    if (n < colon + 4 || unit(file, colon, wide) != ':' || unit(file, colon + 1, wide) != '/' ||
        unit(file, colon + 2, wide) != '/')
        return -1;
    for (unsigned i = 0; i < colon; i++) {
        if (i > 4 || (unit(file, i, wide) | 32) != (u32)"https"[i]) return -1;
        url[i] = "https"[i];
    }
    if (colon < 4) return -1;
    if (n >= sizeof url) return 0;
    for (unsigned i = colon; i < n; i++) {
        unsigned c = unit(file, i, wide);
        if (c <= 32 || c >= 127 || c == '"') return 0;
        url[i] = (char)c;
    }
    url[n] = 0;
    return WxeOpenPage(url, 0) != 0;
}
DISPATCH_IMPORT void __stdcall OutputDebugStringA(const char *);
static int unsupported_options(ShellInfo *info, u32 options) {
    char line[] = "wxe shell: options 0x00000000 are not supported\n";
    for (int i = 28; options; --i, options >>= 4) line[i] = "0123456789abcdef"[options & 15];
    OutputDebugStringA(line);
    return shell_error(info, 50, 31);
}
#include "shell_shortcut.h"
#include "shell_document.h"
#include "elevate.h"
static uint64_t start_approved(void) { return WxeElevate(3, NULL, 0); }
static int execute(ShellInfo *info, int wide) {
    if (!info || info->size != sizeof *info) {
        SetLastError(87);
        return 0;
    }
    info->process = 0;
    // Direct executable launches are synchronous up to process creation.
    // Web pages open in the browser, shortcuts start their program, documents
    // and folders open as from the Finder.
    // Shares are reached by their path and files carry no zone, so the options
    // for a drive letter (0x80) and against zone checks (0x800000) change
    // nothing. Neither do NOASYNC, NO_UI, NO_CONSOLE and ASYNCOK.
    enum { ITEM_LIST = 4, KEEP_PROCESS = 0x40, EXPAND_ENV = 0x200 };
    // Classes, context menus, icons, hot keys, monitors, waiting for idle and a
    // site. Bits without a documented meaning are ignored, as on Windows.
    u32 unknown = info->mask & (0x0b20003bu | (wide ? 0 : EXPAND_ENV));
    if (unknown) return unsupported_options(info, unknown);
    int runas = 0;
    if (info->verb && unit(info->verb, 0, wide) && !shell_equal(info->verb, 0, wide, "open")) {
        if (!shell_equal(info->verb, 0, wide, "runas"))
            return shell_error(info, 1155, 31);
        runas = !elevated();
    }
    const void *file = info->file, *dir = info->directory;
    u16 item[260];
    if (info->mask & ITEM_LIST) {
        if (!info->id_list || !(wide ? SHGetPathFromIDListW(info->id_list, item) : SHGetPathFromIDListA(info->id_list, (char *)item)))
            return shell_error(info, 1155, 31); // an item without a file
        file = item;
    }
    if (!file || !unit(file, 0, wide))
        return shell_error(info, 2, 2);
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
    // Blanks around the name and a pair of quotes are not part of it.
    unsigned first = 0, end = n;
    while (first < end && unit(file, first, wide) == ' ') first++;
    while (end > first && unit(file, end - 1, wide) == ' ') end--;
    if (end - first > 1 && unit(file, first, wide) == '"' && unit(file, end - 1, wide) == '"') first++, end--;
    ShellName name;
    if (end - first != n) {
        n = end - first;
        if (n >= (wide ? 512u : 1024u))
            return shell_error(info, 206, 3);
        for (unsigned i = 0; i < n; i++)
            if (wide) name.wide[i] = unit(file, first + i, 1);
            else name.narrow[i] = unit(file, first + i, 0);
        if (wide) name.wide[n] = 0;
        else name.narrow[n] = 0;
        file = &name;
    }
    const u32 found = in_folder(file, dir, wide, &name);
    if (found) file = &name, n = found;
    if (runas && !(n > 4 && shell_equal(file, n - 4, wide, ".lnk"))) return run_as(info, file, dir, wide);
    int page = open_page(file, n, wide);
    if (page > 0) {
        info->instance = 33;
        return 1;
    }
    if (page && n > 4 && shell_equal(file, n - 4, wide, ".lnk"))
        return open_shortcut(info, file, wide);
    if (!page) return shell_error(info, 1155, 31);
    if (n < 4 || !shell_equal(file, n - 4, wide, ".exe"))
        return open_document(info, file, dir, wide);
    Result child;
    if (!launch(file, info->parameters, NULL, dir && unit(dir, 0, wide) ? dir : NULL,
                NULL, NULL, &child, wide, 0, NULL, NULL, 512 | ((u32)info->show & 15) << 10)) {
        u32 err = GetLastError();
        if (err == NEEDS_ADMINISTRATOR) return elevate(info, file, info->parameters, dir, wide);
        return shell_error(info, err, err == 2 ? 2 : 8);
    }
    dispatch_close(child.thread);
    if (info->mask & KEEP_PROCESS)
        info->process = child.process;
    else
        dispatch_close(child.process);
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
#ifdef _WIN64
        // The thread ends together with the handle of its process.
        state = ended(c) ? 1 : 2;
#else
        state = c->done ? 1 : WxePollChild(c->tid, &c->code, 0);
#endif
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
__declspec(dllexport) u32 WxeProcessId(uintptr_t h) { return WxeNativeProcessId(h); }
#endif
#ifdef _M_IX86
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
#endif
int WIN(GetExitCodeProcess, 8) GetExitCodeProcess(uintptr_t h, u32 *out) {
    if (out && h == UINTPTR_MAX) {
        *out = 259; // STILL_ACTIVE: a self query is necessarily live.
        return 1;
    }
    if (!out) {
        SetLastError(87);
        return 0;
    }
#ifdef _M_IX86
    if ((h >> 24) == 0x52)
        return wxe_call(0x2dd, h, 2, U(out), 0);
    if (h & 1) {
        SetLastError(6);
        return 0;
    }
    return poll(h, out) != 0;
#else
    return WxeNativeExitCode(h, out);
#endif
}
u32 WIN(WaitForInputIdle, 8) WaitForInputIdle(uintptr_t h, u32 ms) {
    u32 start = GetTickCount();
    for (;;) {
#ifdef _WIN64
        u32 state = WxePollIdle(h, NULL, 1);
#else
        enter();
        Child *c = (h & 1) ? NULL : lookup(h);
        u32 state = !c ? 0 : c->done ? 1 : WxePollIdle(c->tid, &c->code);
        if (state == 1)
            c->done = 1; // Preserve exit status for GetExitCodeProcess.
        leave();
#endif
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
static u32 WxePriorityClass(uintptr_t process, uintptr_t wanted, u32 op) { return (u32)wxe_call(0x31f, process, wanted, op, 0); }
#else
DISPATCH_IMPORT u32 WxePriorityClass(uintptr_t, uintptr_t, u32);
#endif
// The kernel keeps the class. A child that has ended still has its last
// known one, which only its creator remembers.
static u32 priority_class(uintptr_t handle, u32 wanted) {
    if (handle == UINTPTR_MAX) return WxePriorityClass(handle, wanted, 0);
#ifdef _WIN64
    return WxePriorityClass(handle, wanted, 0);
#else
    u32 class = 0;
    if (!wanted) {
        enter();
        Child *child = (handle & 1) ? NULL : lookup(handle);
        if (child) class = child->priority;
        leave();
    }
    if (!class) SetLastError(6);
    return class;
#endif
}
int WIN(SetPriorityClass, 8) SetPriorityClass(uintptr_t handle, u32 class) {
    if (!class) {
        SetLastError(87);
        return 0;
    }
    return priority_class(handle, class) != 0;
}
u32 WIN(GetPriorityClass, 4) GetPriorityClass(uintptr_t handle) { return priority_class(handle, 0); }

#ifdef _WIN64
static int process_information(uintptr_t handle, u32 class, void *data, u32 size, u32 op) {
    enum { POWER_THROTTLING = 4, CLASSES = 13 };
    u32 error = class >= CLASSES || !data || (class == POWER_THROTTLING && size != 12) ? 87
              : class != POWER_THROTTLING ? 50 : 0;
    if (error) {
        SetLastError(error);
        return 0;
    }
    return WxePriorityClass(handle, (uintptr_t)data, op) != 0;
}
__declspec(dllexport) int GetProcessInformation(uintptr_t process, u32 class, void *data, u32 size) {
    return process_information(process, class, data, size, 1);
}
__declspec(dllexport) int SetProcessInformation(uintptr_t process, u32 class, void *data, u32 size) {
    return process_information(process, class, data, size, 2);
}
#endif

// ExitProcess closes the caller's remaining handles. Release owned child
// processes through the same nonblocking operation as the final CloseHandle.
// No shared-address-space worker is represented here. Explicit termination
// by the anyOS supervisor continues to use the kernel's cascade path.
void release_children(void) {
    enter();
#ifdef _WIN64
    for (unsigned i = 0; i < JOB_COUNT; ++i)
        // This process may be a member and keeps the status that it ends with.
        if (jobs[i].flags & KILL_ON_CLOSE) WxeRestrict(JOB_END_OTHERS, jobs[i].id, 0);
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
void wxe_registry_exit(void);
int WIN(TerminateProcess, 8) TerminateProcess(uintptr_t process, u32 code) {
    if (process == UINTPTR_MAX) {
        wxe_registry_exit(); // The system keeps loaded hives, however a process ends.
        WxeExitProcess(code);
    }
#ifdef _WIN64
    if (!process) {
        SetLastError(87);
        return 0;
    }
    u32 status = NtTerminateProcess(process, code);
    if (status) SetLastError(status == 0xc0000008u ? 6 : 5);
    return !status;
#else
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
#endif
}
#ifndef _M_IX86
__declspec(dllexport) __declspec(noreturn) void WxeDispatchExit(u32 code) {
    __atomic_store_n(&process_shutdown, 1, __ATOMIC_RELEASE);
    release_children();
    wxe_registry_exit();
    WxeExitProcess(code);
}
#endif
