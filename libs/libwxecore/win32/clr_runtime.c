// SPDX-License-Identifier: MIT
// Security, calendar, text and process services that .NET Framework and other
// language runtimes import. Shared by PE32 and PE32+.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
typedef uint8_t u8;
#endif

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

// ---- Access control lists
typedef struct {
    u8 revision, zero;
    u16 bytes, count, reserved;
} Acl;
int API GetAce(Acl *, u32, void **);
int API AddAccessAllowedAce(Acl *, u32, u32, const u8 *);
int API GetAclInformation(Acl *, u32 *, u32, u32);
int API IsValidSid(const u8 *);
int API IsValidSecurityDescriptor(const void *);

int WIN(AddAccessAllowedAceEx, 20) AddAccessAllowedAceEx(Acl *acl, u32 revision, u32 flags, u32 mask, const u8 *sid) {
    u8 *ace;
    if (flags & ~0x1fu) return fail(87);
    if (!AddAccessAllowedAce(acl, revision, mask, sid) || !GetAce(acl, acl->count - 1u, (void **)&ace)) return 0;
    ace[1] = (u8)flags;
    return 1;
}
int WIN(DeleteAce, 8) DeleteAce(Acl *acl, u32 index) {
    u32 info[3]; // entries, bytes in use, bytes free
    u8 *ace;
    if (!GetAclInformation(acl, info, sizeof info, 2) || !GetAce(acl, index, (void **)&ace)) return 0;
    u32 size = ace[2] | (u32)ace[3] << 8;
    for (u8 *end = (u8 *)acl + info[1]; ace + size < end; ++ace) *ace = ace[size];
    --acl->count;
    return 1;
}
WIN(GetSidIdentifierAuthority, 4) u8 *GetSidIdentifierAuthority(u8 *sid) {
    SetLastError(IsValidSid(sid) ? 0 : 1337);
    return sid ? sid + 2 : 0;
}
// anyOS stores no access list with an object. The caller must not believe
// that its rule is in force.
int WIN(SetKernelObjectSecurity, 12) SetKernelObjectSecurity(uintptr_t object, u32 info, const void *descriptor) {
    if (!object) return fail(6);
    return fail(!info || !IsValidSecurityDescriptor(descriptor) ? 87 : 50);
}

// ---- Software restriction levels. No policy exists, so a program is fully
// trusted. A lower level needs a restricted token, which is not made here.
enum { FULLY_TRUSTED = 0x40000, LEVEL = 0x5afe0000, NULL_IF_EQUAL = 1, COMPARE_ONLY = 2 };
int API DuplicateTokenEx(uintptr_t, u32, const void *, u32, u32, uintptr_t *);
int WIN(SaferCreateLevel, 20) SaferCreateLevel(u32 scope, u32 id, u32 flags, uintptr_t *level, void *reserved) {
    if ((scope != 1 && scope != 2) || flags != 1 || !level || reserved) return fail(87);
    if (id != FULLY_TRUSTED && id != 0x20000 && id != 0x10000 && id != 0x1000 && id) return fail(87);
    *level = LEVEL | id >> 12;
    return 1;
}
int WIN(SaferCloseLevel, 4) SaferCloseLevel(uintptr_t level) {
    return (level & ~(uintptr_t)0xffff) == LEVEL ? 1 : fail(6);
}
int WIN(SaferComputeTokenFromLevel, 20)
SaferComputeTokenFromLevel(uintptr_t level, uintptr_t token, uintptr_t *out, u32 flags, u32 *result) {
    if ((level & ~(uintptr_t)0xffff) != LEVEL) return fail(6);
    if ((level & 0xffff) != FULLY_TRUSTED >> 12) return fail(50);
    if (flags & COMPARE_ONLY) {
        if (!result) return fail(87);
        *result = 0;
        return 1;
    }
    if (!out) return fail(87);
    *out = 0;
    if (flags & NULL_IF_EQUAL) return 1;
    return token ? DuplicateTokenEx(token, 0, 0, 2, 1, out) : fail(50);
}

// ---- Memory and heaps
// VirtualAlloc refuses MEM_WRITE_WATCH, so no address belongs to such a region.
u32 WIN(GetWriteWatch, 24)
GetWriteWatch(u32 flags, void *base, size_t size, void **pages, uintptr_t *count, u32 *granularity) {
    (void)flags, (void)base, (void)size, (void)pages, (void)count, (void)granularity;
    fail(87);
    return UINT32_MAX;
}
u32 WIN(ResetWriteWatch, 8) ResetWriteWatch(void *base, size_t size) {
    (void)base, (void)size;
    fail(87);
    return UINT32_MAX;
}
int WIN(HeapQueryInformation, 20)
HeapQueryInformation(uintptr_t heap, u32 kind, u32 *out, size_t size, size_t *need) {
    if (!heap || kind) return fail(87);
    if (need) *need = 4;
    if (!out || size < 4) return fail(122);
    *out = 0; // a standard heap without look-asides
    return 1;
}

// ---- Calendars and times by locale number
int API LCIDToLocaleName(u32, u16 *, int, u32);
int API GetCalendarInfoEx(const u16 *, u32, const u16 *, u32, u16 *, int, u32 *);
int API GetLocaleInfoW(u32, u32, u16 *, int);
int WIN(GetCalendarInfoW, 24) GetCalendarInfoW(u32 locale, u32 calendar, u32 type, u16 *out, int room, u32 *value) {
    u16 name[85];
    return LCIDToLocaleName(locale, name, 85, 0) ? GetCalendarInfoEx(name, calendar, 0, type, out, room, value) : fail(87);
}
int WIN(EnumCalendarInfoExW, 16)
EnumCalendarInfoExW(int(API *each)(const u16 *, u32), u32 locale, u32 calendar, u32 type) {
    u16 text[256];
    if (!each) return fail(87);
    if (calendar == UINT32_MAX) calendar = 1; // only the Gregorian calendar exists
    if (type & 0x20000000) return fail(1004);
    if (!GetCalendarInfoW(locale, calendar, type, text, 256, 0)) return 0;
    each(text, calendar);
    return 1;
}
int WIN(EnumTimeFormatsW, 12) EnumTimeFormatsW(int(API *each)(const u16 *), u32 locale, u32 flags) {
    u16 format[80];
    if (!each) return fail(87);
    if (flags & ~0x80000002u) return fail(1004);
    if (!GetLocaleInfoW(locale, flags & 2 ? 0x79 : 0x1003, format, 80)) return 0;
    each(format);
    return 1;
}

// ---- Shell text helpers
WIN(PathAddBackslashW, 4) u16 *PathAddBackslashW(u16 *path) {
    u32 n = 0;
    while (path && n < 260 && path[n]) ++n;
    if (!path || n == 260 || (n == 259 && path[n - 1] != '\\')) return 0;
    if (n && path[n - 1] != '\\') {
        path[n++] = '\\';
        path[n] = 0;
    }
    return path + n;
}
int __stdcall PathCommonPrefixW(const u16 *, const u16 *, u16 *);
int WIN(PathIsPrefixW, 8) PathIsPrefixW(const u16 *prefix, const u16 *path) {
    int n = 0;
    if (!prefix || !path) return 0;
    while (prefix[n]) ++n;
    return PathCommonPrefixW(path, prefix, 0) == n;
}
// Only a name without an extension gets one. NULL stands for ".exe".
int WIN(PathAddExtensionW, 8) PathAddExtensionW(u16 *path, const u16 *extension) {
    u32 n = 0, dot = 0, m = 0;
    if (!path) return 0;
    if (!extension) extension = L".exe";
    for (; path[n]; ++n) {
        if (path[n] == '.') dot = 1;
        if (path[n] == '\\' || path[n] == ' ') dot = 0;
    }
    while (extension[m]) ++m;
    if (dot || n + m >= 260) return 0;
    for (u32 i = 0; i <= m; ++i) path[n + i] = extension[i];
    return 1;
}
static int parse_integer(const char *s, const u16 *w, u32 flags, int64_t *out) {
    if ((!s && !w) || !out || flags > 1) return 0;
#define AT(i) (s ? (u16)(uint8_t)s[i] : w[i])
    size_t i = 0;
    while (AT(i) == ' ' || (AT(i) >= 9 && AT(i) <= 13)) ++i;
    int negative = AT(i) == '-', digits = 0;
    if (AT(i) == '-' || AT(i) == '+') ++i;
    uint64_t v = 0;
    if ((flags & 1) && AT(i) == '0' && (AT(i + 1) | 32) == 'x') { // STIF_SUPPORT_HEX, never negative
        negative = 0;
        for (i += 2;; ++i, ++digits) {
            u32 c = AT(i), letter = (c | 32) - 'a';
            if (c - '0' > 9 && letter > 5) break;
            v = v * 16 + (c - '0' <= 9 ? c - '0' : letter + 10);
        }
    } else for (; AT(i) >= '0' && AT(i) <= '9'; ++i, ++digits) v = v * 10 + (u32)(AT(i) - '0');
#undef AT
    if (!digits) return 0;
    *out = (int64_t)(negative ? 0 - v : v);
    return 1;
}
int WIN(StrToInt64ExA, 12) StrToInt64ExA(const char *s, u32 flags, int64_t *out) { return parse_integer(s, NULL, flags, out); }
int WIN(StrToInt64ExW, 12) StrToInt64ExW(const u16 *s, u32 flags, int64_t *out) { return parse_integer(NULL, s, flags, out); }
int WIN(StrToIntExA, 12) StrToIntExA(const char *s, u32 flags, int *out) {
    int64_t v;
    if (!out || !parse_integer(s, NULL, flags, &v)) return 0;
    *out = (int)v;
    return 1;
}
int WIN(StrToIntExW, 12) StrToIntExW(const u16 *s, u32 flags, int *out) {
    int64_t v;
    if (!out || !parse_integer(NULL, s, flags, &v)) return 0;
    *out = (int)v;
    return 1;
}

// The new extension takes the place of the old one, or follows the name.
int WIN(PathRenameExtensionW, 8) PathRenameExtensionW(u16 *path, const u16 *extension) {
    u32 n = 0, end = 0, m = 0;
    int dot = 0;
    if (!path || !extension) return 0;
    for (; path[n]; ++n) {
        if (path[n] == '.') end = n, dot = 1;
        if (path[n] == '\\' || path[n] == ' ') dot = 0;
    }
    if (!dot) end = n;
    while (extension[m]) ++m;
    if (end + m >= 260) return 0;
    for (u32 i = 0; i <= m; ++i) path[end + i] = extension[i];
    return 1;
}
WIN(StrRChrW, 12) const u16 *StrRChrW(const u16 *start, const u16 *end, u16 c) {
    const u16 *found = 0;
    for (; start && (end ? start < end : *start != 0); ++start)
        if (*start == c) found = start;
    return found;
}

// ---- Processes, files and the console
int API GetThreadTimes(uintptr_t, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
int WIN(QueryThreadCycleTime, 8) QueryThreadCycleTime(uintptr_t thread, uint64_t *cycles) {
    uint64_t created, ended, kernel, user;
    if (!cycles) return fail(87);
    if (!GetThreadTimes(thread, &created, &ended, &kernel, &user)) return 0;
    *cycles = (kernel + user) * 100; // counted in nanoseconds of processor time
    return 1;
}
uintptr_t API FindFirstFileA(const char *, void *);
uintptr_t WIN(FindFirstFileExA, 24)
FindFirstFileExA(const char *name, u32 level, void *out, u32 op, const void *filter, u32 flags) {
    (void)flags; // case, fetch size and links only guide the search
    if (level > 1 || op > 1 || filter || !out) {
        fail(level > 1 || !out ? 87 : 50);
        return UINTPTR_MAX;
    }
    return FindFirstFileA(name, out);
}
// The clock belongs to the system administration of anyOS.
int WIN(SetLocalTime, 4) SetLocalTime(const void *time) { return fail(time ? 1314 : 87); }
int WIN(Beep, 8) Beep(u32 frequency, u32 ms) {
    (void)ms;
    return fail(frequency < 37 || frequency > 32767 ? 87 : 31);
}
static u8 console_left;
int WIN(FreeConsole, 0) FreeConsole(void) {
    return __atomic_exchange_n(&console_left, 1, __ATOMIC_RELAXED) ? fail(87) : 1;
}
int WIN(AttachConsole, 4) AttachConsole(u32 process) {
    if (process != UINT32_MAX) return fail(6);
    return __atomic_exchange_n(&console_left, 0, __ATOMIC_RELAXED) ? 1 : fail(5);
}
u32 WIN(WNetGetConnectionW, 12) WNetGetConnectionW(const u16 *local, u16 *remote, u32 *length) {
    (void)remote;
    if (!local || !length) return 487;
    return local[0] && local[1] == ':' && !local[2] ? 2250 : 1200; // not connected, no such device
}

// Modules that error reporting should ask about a crash of this process. The
// list only describes a wish. No reporting service reads it here, as in
// Windows with that service switched off.
static struct { u16 path[260]; void *context; } modules[16];
static u8 modules_busy;
static u32 runtime_module(const u16 *path, void *context, int add) {
    u32 n = 0, slot = 16, room = 16, hr = 0;
    while (path && n < 260 && path[n]) ++n;
    if (!n || n == 260) return 0x80070057;
    while (__atomic_test_and_set(&modules_busy, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
    for (u32 i = 16; i--;) {
        if (!modules[i].path[0]) {
            room = i;
            continue;
        }
        u32 k = 0;
        while (k < n && modules[i].path[k] == path[k]) ++k;
        if (k == n && !modules[i].path[n] && modules[i].context == context) slot = i;
    }
    if (!add) {
        if (slot < 16) modules[slot].path[0] = 0;
        else hr = 0x80070490; // ERROR_NOT_FOUND
    } else if (slot == 16) {
        if (room == 16) hr = 0x8007007a; // ERROR_INSUFFICIENT_BUFFER
        else {
            for (u32 k = 0; k <= n; ++k) modules[room].path[k] = path[k];
            modules[room].context = context;
        }
    }
    __atomic_clear(&modules_busy, __ATOMIC_RELEASE);
    return hr;
}
u32 WIN(WerRegisterRuntimeExceptionModule, 8) WerRegisterRuntimeExceptionModule(const u16 *path, void *context) {
    return runtime_module(path, context, 1);
}
u32 WIN(WerUnregisterRuntimeExceptionModule, 8) WerUnregisterRuntimeExceptionModule(const u16 *path, void *context) {
    return runtime_module(path, context, 0);
}

// Sum of all words with carry, without the stored value, plus the length
WIN(CheckSumMappedFile, 16) void *CheckSumMappedFile(u8 *image, u32 size, u32 *stored, u32 *computed) {
    if (!image || size < 64 || !stored || !computed) return (void *)(uintptr_t)fail(87);
    u32 at = *(const u32 *)(image + 60);
    if (image[0] != 'M' || image[1] != 'Z' || at > size || size - at < 0x5c || *(const u32 *)(image + at) != 0x4550) {
        fail(193);
        return 0;
    }
    u32 field = at + 0x58, sum = 0;
    for (u32 i = 0; i < size; i += 2) {
        u32 word = i + 1 < size ? image[i] | (u32)image[i + 1] << 8 : image[i];
        if (i < field || i >= field + 4) sum += word;
        sum = (sum & 0xffff) + (sum >> 16);
    }
    *stored = *(const u32 *)(image + field);
    *computed = sum + size;
    return image + at;
}

// ---- COM
typedef struct { u8 bytes[16]; } Guid;
u32 API CLSIDFromProgID(const u16 *, Guid *);
u32 API CoGetObjectContext(const Guid *, void **);
u32 WIN(CLSIDFromProgIDEx, 8) CLSIDFromProgIDEx(const u16 *name, Guid *id) { return CLSIDFromProgID(name, id); }
// The apartment keeps its context alive, so the token stays valid with it.
u32 WIN(CoGetContextToken, 4) CoGetContextToken(uintptr_t *token) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    void *context;
    if (!token) return 0x80004003;
    *token = 0;
    u32 hr = CoGetObjectContext(&unknown, &context);
    if (hr) return hr;
    ((u32(API *)(void *))(*(void ***)context)[2])(context);
    *token = (uintptr_t)context;
    return 0;
}
// A stream holds the key of a table entry, see com_stream.h.
u32 WIN(CoGetMarshalSizeMax, 24)
CoGetMarshalSizeMax(u32 *bytes, const Guid *iid, void *object, u32 context, void *data, u32 flags) {
    (void)data, (void)flags;
    if (!bytes || !iid || !object) return 0x80070057;
    if (context < 3) { // for another process
        *bytes = 164;
        return 0;
    }
#ifdef _M_IX86
    *bytes = 0; // PE32 has proxies for few interfaces only
    return 0x80004001;
#else
    *bytes = 16;
    return 0;
#endif
}
// Nobody would call the observer.
u32 WIN(CoRegisterInitializeSpy, 8) CoRegisterInitializeSpy(void *spy, uint64_t *cookie) {
    return spy && cookie ? 0x80004001 : 0x80070057;
}
u32 WIN(CoRevokeInitializeSpy, 8) CoRevokeInitializeSpy(uint64_t cookie) {
    (void)cookie;
    return 0x80070057;
}

#ifndef _M_IX86
// ---- Counterparts that PE32 already had
int DeleteFileW(const u16 *);
DISPATCH_IMPORT int RemoveDirectoryW(const u16 *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int CopyFileW(const u16 *, const u16 *, int);
size_t HeapSize(uintptr_t, u32, const void *);
static int widen(const char *name, u16 out[260]) {
    return name && MultiByteToWideChar(0, 0, name, -1, out, 260) ? 1 : fail(name ? 206 : 87);
}
__declspec(dllexport) int RemoveDirectoryA(const char *name) {
    u16 path[260];
    return widen(name, path) && RemoveDirectoryW(path);
}
__declspec(dllexport) int CopyFileA(const char *from, const char *to, int keep) {
    u16 a[260], b[260];
    return widen(from, a) && widen(to, b) && CopyFileW(a, b, keep);
}
__declspec(dllexport) int HeapValidate(uintptr_t heap, u32 flags, const void *block) {
    if (!heap || (flags & ~1u)) return fail(87);
    return !block || HeapSize(heap, flags, block) != SIZE_MAX;
}
// Free blocks are merged as they are released. The result is the size of the
// largest free block, which is not known.
__declspec(dllexport) size_t HeapCompact(uintptr_t heap, u32 flags) {
    (void)flags;
    return fail(heap ? 0 : 6);
}
__declspec(dllexport) int HeapWalk(uintptr_t heap, void *entry) { return fail(heap && entry ? 50 : 87); }
__declspec(dllexport) int StrCmpW(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a - *b;
}
__declspec(dllexport) int StrCmpNW(const u16 *a, const u16 *b, int n) {
    for (; n > 0; --n, ++a, ++b)
        if (*a != *b || !*a) return *a - *b;
    return 0;
}
#endif

// ---- Processes
#ifndef _M_IX86
__declspec(dllimport) uintptr_t CreateToolhelp32Snapshot(u32, u32);
__declspec(dllimport) int Process32FirstW(uintptr_t, void *);
__declspec(dllimport) int Process32NextW(uintptr_t, void *);
__declspec(dllimport) int Thread32First(uintptr_t, void *);
__declspec(dllimport) int Thread32Next(uintptr_t, void *);
__declspec(dllimport) uintptr_t OpenProcess(u32, int, u32);
__declspec(dllimport) u32 WxeNtQuerySystemInformation(u32, void *, u32, u32 *);
#else
uintptr_t API CreateToolhelp32Snapshot(u32, u32);
int API Process32FirstW(uintptr_t, void *);
int API Process32NextW(uintptr_t, void *);
int API Thread32First(uintptr_t, void *);
int API Thread32Next(uintptr_t, void *);
uintptr_t API OpenProcess(u32, int, u32);
#define WxeNtQuerySystemInformation(class, out, bytes, used) wxe_call(0x11, class, U(out), bytes, U(used))
#endif
int API GetProcessTimes(uintptr_t, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
typedef struct {
    u32 size, usage, pid;
    uintptr_t heap;
    u32 module, threads, parent;
    int priority;
    u32 flags;
    u16 name[260];
} ProcessEntry;
// A list that is too short is filled and reported as full. Callers repeat
// the call with a larger one.
int WIN(K32EnumProcesses, 12) K32EnumProcesses(u32 *ids, u32 bytes, u32 *used) {
    if (!used || (!ids && bytes)) return fail(87);
    uintptr_t list = CreateToolhelp32Snapshot(2, 0); // TH32CS_SNAPPROCESS
    if (list == UINTPTR_MAX) return 0;
    ProcessEntry entry = {.size = sizeof entry};
    u32 n = 0;
    for (int more = Process32FirstW(list, &entry); more && n < bytes / 4; more = Process32NextW(list, &entry))
        ids[n++] = entry.pid;
    dispatch_close(list);
    *used = n * 4;
    return 1;
}
#ifdef _M_IX86
int WIN(EnumProcesses, 12) EnumProcesses(u32 *ids, u32 bytes, u32 *used) { return K32EnumProcesses(ids, bytes, used); }
#endif

// ---- System information
typedef struct {
    u32 next, thread_count;
    uint64_t private_working_set;
    u32 hard_faults, thread_peak;
    uint64_t cycles, created, user, kernel;
    u16 name_bytes, name_capacity;
    u16 *name;
    int priority;
    uintptr_t pid, parent;
    u32 handles, session;
    uintptr_t key, virtual_peak, virtual_size;
    u32 faults;
    uintptr_t working_set_peak, working_set, quota[4], pagefile, pagefile_peak, private_pages;
    uint64_t io[6];
} SystemProcess;
typedef struct {
    uint64_t kernel, user, created;
    u32 wait;
    uintptr_t start, pid, tid;
    int priority, base;
    u32 switches, state, reason;
} SystemThread;
typedef struct { u32 size, usage, tid, pid; int priority, delta; u32 flags; } ThreadEntry;
_Static_assert(sizeof(SystemProcess) == (sizeof(void *) == 4 ? 184 : 256) &&
               sizeof(SystemThread) == (sizeof(void *) == 4 ? 64 : 80), "SYSTEM_PROCESS_INFORMATION");

// SystemProcessInformation: the processes and threads that Tool Help shows,
// each process followed by its threads and its name. Memory and I/O figures
// stay zero, and the state of a thread is unknown (7).
static u32 system_processes(uint8_t *out, u32 bytes, u32 *used) {
    uintptr_t list = CreateToolhelp32Snapshot(6, 0);
    if (list == UINTPTR_MAX) return 0xc0000022u;
    ProcessEntry entry = {.size = sizeof entry};
    SystemProcess *last = NULL;
    u32 need = 0;
    for (int more = Process32FirstW(list, &entry); more; more = Process32NextW(list, &entry)) {
        ThreadEntry t = {.size = sizeof t};
        u32 start = need, count = 0, length = 0;
        while (entry.name[length]) ++length;
        for (int go = Thread32First(list, &t); go; go = Thread32Next(list, &t)) {
            if (t.pid != entry.pid) continue;
            u32 at = start + sizeof(SystemProcess) + count++ * sizeof(SystemThread);
            if (at + sizeof(SystemThread) <= bytes)
                *(SystemThread *)(out + at) = (SystemThread){.pid = t.pid, .tid = t.tid, .priority = t.priority,
                                                             .base = t.priority, .state = 7};
        }
        u32 text = start + sizeof(SystemProcess) + count * sizeof(SystemThread);
        need = (text + 2 * (length + 1) + 7) & ~7u;
        if (need > bytes) continue;
        SystemProcess *p = (SystemProcess *)(out + start);
        *p = (SystemProcess){.thread_count = count, .thread_peak = count, .name = (u16 *)(out + text),
                             .name_bytes = (u16)(2 * length), .name_capacity = (u16)(2 * (length + 1)),
                             .priority = entry.priority, .pid = entry.pid, .parent = entry.parent, .session = 1};
        for (u32 i = 0; i <= length; ++i) p->name[i] = entry.name[i];
        uintptr_t process = OpenProcess(0x1000, 0, entry.pid); // Query limited information
        if (process) {
            uint64_t ended;
            GetProcessTimes(process, &p->created, &ended, &p->kernel, &p->user);
            dispatch_close(process);
        }
        if (last) last->next = (u32)((uint8_t *)p - (uint8_t *)last);
        last = p;
    }
    dispatch_close(list);
    if (used) *used = need;
    return need > bytes ? 0xc0000004u : 0; // STATUS_INFO_LENGTH_MISMATCH
}

u32 WIN(NtQuerySystemInformation, 16) NtQuerySystemInformation(u32 class, void *out, u32 bytes, u32 *used) {
    if (class == 5) return system_processes(out, out ? bytes : 0, used);
#ifdef _M_IX86
    if (!class) { // SystemBasicInformation has narrow addresses here.
        u32 wide[16], all;
        if (used) *used = 44;
        if (bytes != 44) return 0xc0000004u;
        u32 status = WxeNtQuerySystemInformation(0, wide, sizeof wide, &all);
        if (status) return status;
        u32 *info = out;
        for (u32 i = 0; i < 7; ++i) info[i] = wide[i];
        info[7] = wide[8];
        info[8] = 0x7ffeffff;
        info[9] = wide[12];
        info[10] = wide[14] & 255;
        return 0;
    }
#endif
    return WxeNtQuerySystemInformation(class, out, bytes, used);
}
