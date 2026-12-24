// SPDX-License-Identifier: MIT
// Win64 current-process inspection. The loader owns the module paths,
// including DOS filenames of images launched under the WXE drive.
#include <stdint.h>
#include <stddef.h>
#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)

IMPORT uintptr_t GetCurrentProcess(void);
IMPORT void SetLastError(unsigned);
IMPORT unsigned GetModuleFileNameW(uintptr_t, uint16_t *, unsigned);
IMPORT unsigned GetModuleFileNameA(uintptr_t, char *, unsigned);

IMPORT unsigned WxeProcessQuery(uintptr_t, unsigned, void *);
IMPORT int WxeCloseHandle(uintptr_t);
uintptr_t wxe_child_process(uintptr_t, unsigned, int);

static int reject(unsigned error) {
    SetLastError(error);
    return 0;
}

IMPORT unsigned GetProcessId(uintptr_t);
IMPORT unsigned GetCurrentProcessId(void);
// The pseudo handle or a real handle to the calling process
static int own_process(uintptr_t process) {
    return process == GetCurrentProcess() || (process && GetProcessId(process) == GetCurrentProcessId());
}

static unsigned module_path(uintptr_t process, uintptr_t module, void *out, unsigned cap, int wide) {
    if (!out || !cap)
        return reject(87);
    if (!own_process(process)) {
        if (!process) return reject(6);
        uintptr_t own = process >> 24 == 0x51 << 8 ? wxe_child_process(process, 0x1000, 0) : process;
        if (cap > 0xffff) cap = 0xffff;
        // A library is named by its base at the start of a buffer of our own.
        uint16_t path[1024];
        __builtin_memcpy(path, &module, sizeof module);
        unsigned count = !own ? 0 : module ? WxeProcessQuery(own, (wide ? 7 : 8) | 1024 << 8, path)
                                           : WxeProcessQuery(own, (wide ? 5 : 6) | cap << 8, out);
        if (module && count) {
            if (count > cap) count = cap;
            unsigned text = count < cap ? count : cap - 1;
            __builtin_memcpy(out, path, wide ? 2 * text : text);
            if (wide) ((uint16_t *)out)[text] = 0;
            else ((char *)out)[text] = 0;
        }
        if (own && own != process) WxeCloseHandle(own);
        if (count >= cap) SetLastError(122);
        return count;
    }
    unsigned count = wide ? GetModuleFileNameW(module, out, cap) : GetModuleFileNameA(module, out, cap);
    if (!count)
        return reject(6);
    if (count >= cap)
        SetLastError(122);
    return count;
}

EXPORT unsigned K32GetModuleFileNameExW(uintptr_t process, uintptr_t module, uint16_t *out, unsigned cap) {
    return module_path(process, module, out, cap, 1);
}
EXPORT unsigned K32GetModuleFileNameExA(uintptr_t process, uintptr_t module, char *out, unsigned cap) {
    return module_path(process, module, out, cap, 0);
}

// The loader reports an absolute DOS path for images inside WXE's sole
// C: volume and an absolute anyOS path for binaries launched outside it.
// Keep the two device namespaces distinct and preserve the executable name.
static unsigned device_path(uintptr_t process, void *out, unsigned cap, int wide) {
    unsigned n = module_path(process, 0, out, cap, wide);
    if (!n)
        return 0;
    uint16_t *w = out;
    unsigned char *a = out;
    unsigned first = wide ? w[0] : a[0];
    unsigned skip = 0;
    const char *device = "\\Device\\AnyOSRoot";
    if (first != '/') {
        if (n < 3 || (first != 'C' && first != 'c') ||
            (wide ? w[1] : a[1]) != ':' || (wide ? w[2] : a[2]) != '\\')
            return reject(n >= cap ? 122 : 161);
        device = "\\Device\\HarddiskVolume1";
        skip = 2;
    }
    unsigned prefix = 0;
    while (device[prefix]) ++prefix;
    if (prefix >= cap || n - skip >= cap - prefix) {
        if (wide) w[0] = 0;
        else a[0] = 0;
        return reject(122);
    }
    // Shift the suffix, including the terminator, backwards in place.
    for (unsigned i = n + 1; i > skip; ) {
        --i;
        unsigned j = i - skip + prefix;
        if (wide) w[j] = w[i] == '/' ? '\\' : w[i];
        else a[j] = a[i] == '/' ? '\\' : a[i];
    }
    for (unsigned i = 0; i < prefix; ++i) {
        if (wide) w[i] = device[i];
        else a[i] = device[i];
    }
    return prefix + n - skip;
}

EXPORT unsigned K32GetProcessImageFileNameW(uintptr_t process, uint16_t *out, unsigned cap) {
    return device_path(process, out, cap, 1);
}
EXPORT unsigned K32GetProcessImageFileNameA(uintptr_t process, char *out, unsigned cap) {
    return device_path(process, out, cap, 0);
}

static int image_path(uintptr_t process, unsigned flags, void *out, unsigned *size, int wide) {
    if (!size || !out || flags > 1)
        return reject(87);
    unsigned count = flags ? device_path(process, out, *size, wide)
                           : module_path(process, 0, out, *size, wide);
    if (!count || count >= *size)
        return 0;
    *size = count;
    return 1;
}

EXPORT int QueryFullProcessImageNameW(uintptr_t process, unsigned flags, uint16_t *out, unsigned *size) {
    return image_path(process, flags, out, size, 1);
}
EXPORT int QueryFullProcessImageNameA(uintptr_t process, unsigned flags, char *out, unsigned *size) {
    return image_path(process, flags, out, size, 0);
}

IMPORT uintptr_t WxeCpuAffinity(unsigned, uintptr_t, uintptr_t);
typedef struct {
    unsigned architecture, page_size;
    uintptr_t minimum, maximum, mask;
    unsigned count, type, granularity;
    uint16_t level, revision;
} SystemInfo;
_Static_assert(sizeof(SystemInfo) == 48 && offsetof(SystemInfo, mask) == 24, "SYSTEM_INFO ABI");
IMPORT void GetSystemInfo(SystemInfo *);
EXPORT int GetProcessAffinityMask(uintptr_t process, uintptr_t *allowed, uintptr_t *active) {
    if (process != GetCurrentProcess())
        return reject(6);
    if (!allowed || !active)
        return reject(87);
    SystemInfo info = {0};
    GetSystemInfo(&info);
    if (!info.mask)
        return reject(31);
    uintptr_t mask = WxeCpuAffinity(0, 0, 0);
    if (!mask || (mask & ~info.mask)) return reject(31);
    *active = info.mask;
    *allowed = mask;
    return 1;
}

// anyOS exposes one flat processor group. Model each schedulable CPU as
// an independent virtual core until the HAL exports SMT and package IDs.
typedef struct {
    uintptr_t mask;
    unsigned relationship, padding;
    uint64_t data[2];
} LogicalProcessor;
_Static_assert(sizeof(LogicalProcessor) == 32, "SYSTEM_LOGICAL_PROCESSOR_INFORMATION ABI");

EXPORT int GetLogicalProcessorInformation(LogicalProcessor *out, unsigned *length) {
    if (!length)
        return reject(87);
    SystemInfo info = {0};
    GetSystemInfo(&info);
    if (!info.mask || !info.count || info.count > 64)
        return reject(31);
    unsigned capacity = *length;
    *length = (info.count + 2) * sizeof(*out);
    if (capacity < *length)
        return reject(122);
    if (!out)
        return reject(87);
    for (uintptr_t bits = info.mask; bits; bits &= bits - 1)
        *out++ = (LogicalProcessor){.mask = bits & -bits}; // RelationProcessorCore
    *out++ = (LogicalProcessor){.mask = info.mask, .relationship = 1}; // NUMA node 0
    *out = (LogicalProcessor){.mask = info.mask, .relationship = 3}; // Package
    return 1;
}

// Single-group SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX. The core,
// package and NUMA layouts share their group count and affinity offsets.
typedef struct {
    unsigned relationship, size;
    uint8_t attributes[22];
    uint16_t groups;
    uintptr_t mask;
    uint16_t group, reserved[3];
} ProcessorEx;
typedef struct {
    unsigned relationship, size;
    uint16_t maximum, active;
    uint8_t reserved[20];
    uint8_t maximum_cpus, active_cpus, padding[38];
    uintptr_t mask;
} GroupEx;
_Static_assert(sizeof(ProcessorEx) == 48 && offsetof(ProcessorEx, mask) == 32, "processor ABI");
_Static_assert(sizeof(GroupEx) == 80 && offsetof(GroupEx, mask) == 72, "group ABI");

EXPORT int GetLogicalProcessorInformationEx(unsigned relation, void *buffer, unsigned *length) {
    enum { Core = 0, Numa = 1, Cache = 2, Package = 3, Group = 4, All = 0xffff };
    if (!length || (relation > Group && relation != All))
        return reject(87);
    // No cache sharing or size data is available from the guest HAL.
    if (relation == Cache)
        return reject(50);
    SystemInfo info = {0};
    GetSystemInfo(&info);
    unsigned count = 0;
    for (uintptr_t bits = info.mask; bits; bits &= bits - 1)
        ++count;
    if (!count || count != info.count)
        return reject(31);
    unsigned capacity = *length;
    unsigned rows = relation == All ? count + 2 : relation == Core ? count : relation == Group ? 0 : 1;
    *length = rows * sizeof(ProcessorEx) + (relation == All || relation == Group ? sizeof(GroupEx) : 0);
    if (capacity < *length)
        return reject(122);
    if (!buffer)
        return reject(87);
    ProcessorEx *out = buffer;
    if (relation == All || relation == Core)
        for (uintptr_t bits = info.mask; bits; bits &= bits - 1)
            *out++ = (ProcessorEx){Core, sizeof(ProcessorEx), {0}, 1, bits & -bits, 0, {0}};
    if (relation == All || relation == Numa)
        *out++ = (ProcessorEx){Numa, sizeof(ProcessorEx), {0}, 1, info.mask, 0, {0}};
    if (relation == All || relation == Package)
        *out++ = (ProcessorEx){Package, sizeof(ProcessorEx), {0}, 1, info.mask, 0, {0}};
    if (relation == All || relation == Group)
        *(GroupEx *)out = (GroupEx){Group, sizeof(GroupEx), 1, 1, {0}, count, count, {0}, info.mask};
    return 1;
}

// Process-local, shared by every thread. Like PE32 on x86, alignment
// faults are handled in hardware and SEM_NOALIGNMENTFAULTEXCEPT is ignored.
static unsigned error_mode;
EXPORT unsigned GetErrorMode(void) {
    return __atomic_load_n(&error_mode, __ATOMIC_SEQ_CST);
}
EXPORT unsigned SetErrorMode(unsigned mode) {
    return __atomic_exchange_n(&error_mode, mode & 0x8003u, __ATOMIC_SEQ_CST);
}

// The generated DLL has private writable data in each Windows process.
// CoCreateGuid uses the native entropy provider. Publish only one cookie
// if two threads initialize pointer encoding at the same time.
IMPORT unsigned CoCreateGuid(void *);
extern void RaiseException(unsigned, unsigned, unsigned, const uintptr_t *);
static uintptr_t cookie;
static uintptr_t pointer_cookie(void) {
    uintptr_t current = __atomic_load_n(&cookie, __ATOMIC_ACQUIRE);
    if (!current) {
        uint64_t random[2];
        unsigned status = CoCreateGuid(random);
        if (status) {
            // EncodePointer has no error return. Never replace a failed
            // entropy request by an identity transform or a fixed value.
            RaiseException(status, 1, 0, NULL);
            __builtin_unreachable();
        }
        uintptr_t candidate = (random[0] ^ random[1]) | 1;
        if (__atomic_compare_exchange_n(&cookie, &current, candidate, 0, __ATOMIC_ACQ_REL,
                                        __ATOMIC_ACQUIRE))
            current = candidate;
    }
    return current;
}
EXPORT uintptr_t EncodePointer(uintptr_t value) {
    uintptr_t key = pointer_cookie();
    unsigned shift = key & 63;
    value ^= key;
    return (value >> shift) | (value << (64 - shift));
}
EXPORT uintptr_t DecodePointer(uintptr_t value) {
    uintptr_t key = pointer_cookie();
    unsigned shift = key & 63;
    return ((value << shift) | (value >> (64 - shift))) ^ key;
}

// Win64 CRT state is shared by the API sets, ucrtbase and direct data
// imports. Keep these offsets in sync with task/loader/windows.rs.
#define CRT_BLOCK ((uint8_t *)(uintptr_t)0x00007ffee0007000ULL)

static int configure_arguments(int mode, int wide) {
    if (!mode)
        return 0;
    if (mode != 1) {
        // Match the i386 runtime until wildcard expansion is supported.
        int error = mode == 2 ? 40 : 22;
        *(int *)CRT_BLOCK = error;
        return error;
    }
    // The loader already split the original command line into both arrays.
    // DLLs can request argv after an application edited GetCommandLineW.
    void **args = (void **)(uintptr_t)(wide ? 0x00007ffee0002c80ULL : 0x00007ffee0002900ULL);
    unsigned count = 0;
    while (count < 112 && args[count])
        count++;
    if (count == 112)
        return *(int *)CRT_BLOCK = 22;
    *(unsigned *)(CRT_BLOCK + 8) = count;
    *(void ***)(CRT_BLOCK + (wide ? 24 : 16)) = args;
    return 0;
}

EXPORT int _configure_narrow_argv(int mode) { return configure_arguments(mode, 0); }
EXPORT int _configure_wide_argv(int mode) { return configure_arguments(mode, 1); }
EXPORT char ***__p__environ(void) { return (char ***)(CRT_BLOCK + 0x618); }
EXPORT uint16_t ***__p__wenviron(void) { return (uint16_t ***)(CRT_BLOCK + 0x600); }

EXPORT int _initialize_narrow_environment(void) {
    if (!*__p__environ())
        *__p__environ() = (char **)(CRT_BLOCK + 0x200);
    return 0;
}

EXPORT int _initialize_wide_environment(void) {
    if (!*__p__wenviron())
        *__p__wenviron() = (uint16_t **)(CRT_BLOCK + 0x400);
    return 0;
}

// MSVCRT lock IDs include internal locks and the per-stream range. Use
// separate recursive critical sections, including for locks used by MinGW
// during DLL attach. Each starts unowned with LockCount == -1.
IMPORT void EnterCriticalSection(void *);
IMPORT void LeaveCriticalSection(void *);
enum { CRT_LOCK_COUNT = 32 + 512 };
static uint64_t crt_guards[CRT_LOCK_COUNT][5] = {
    [0 ... CRT_LOCK_COUNT - 1] = {0, UINT32_MAX}
};
EXPORT void _lock(int id) {
    if ((unsigned)id < CRT_LOCK_COUNT)
        EnterCriticalSection(crt_guards[id]);
    else
        *(int *)CRT_BLOCK = 22;
}
EXPORT void _unlock(int id) {
    if ((unsigned)id < CRT_LOCK_COUNT)
        LeaveCriticalSection(crt_guards[id]);
    else
        *(int *)CRT_BLOCK = 22;
}

static unsigned char env_fold(unsigned char c) {
    return c >= 'A' && c <= 'Z' ? c + ('a' - 'A') : c;
}

// The CRT owns its narrow environment separately from Win32's live
// environment. Return its actual entry so successive calls preserve values.
EXPORT char *getenv(const char *name) {
    if (!name || !*name) return NULL;
    char **entries = *__p__environ();
    if (!entries) return NULL;
    for (; *entries; ++entries) {
        char *entry = *entries;
        size_t i = 0;
        while (name[i] && entry[i] && entry[i] != '=' && env_fold(name[i]) == env_fold(entry[i]))
            ++i;
        if (!name[i] && entry[i] == '=')
            return entry + i + 1;
    }
    return NULL;
}

IMPORT uintptr_t WxeObjectInfo(uintptr_t, uintptr_t);
IMPORT unsigned GetLastError(void);
// The program comes first, then its libraries in the order of loading.
EXPORT int K32EnumProcessModules(uintptr_t process, uintptr_t *out, unsigned bytes, unsigned *needed) {
    if (!needed || (bytes && !out)) return reject(998);
    if (process >> 24 == 0x51 << 8) { // from CreateProcess
        uintptr_t own = wxe_child_process(process, 0x410, 0);
        int ok = own && K32EnumProcessModules(own, out, bytes, needed);
        unsigned error = ok ? 0 : GetLastError();
        if (own) WxeCloseHandle(own);
        return ok ? 1 : reject(error);
    }
    unsigned count = 0;
    for (;; ++count) {
        uintptr_t base = WxeObjectInfo(process, 3 + 256ull * count);
        if (!base) break;
        if (count < bytes / sizeof *out) out[count] = base;
    }
    if (!count || GetLastError() != 259) return 0;
    *needed = count * (unsigned)sizeof *out;
    return 1;
}
EXPORT int K32EnumProcessModulesEx(uintptr_t process, uintptr_t *out, unsigned bytes, unsigned *needed, unsigned filter) {
    if (filter > 3) return reject(87);
    if (filter != 1) return K32EnumProcessModules(process, out, bytes, needed);
    if (!needed) return reject(998);
    *needed = 0; // LIST_MODULES_32BIT, of which a Win64 process has none
    return 1;
}
EXPORT unsigned K32GetModuleBaseNameW(uintptr_t process, uintptr_t module, uint16_t *out, unsigned cap) {
    if (!out || !cap) return reject(87);
    uint16_t path[1024];
    unsigned n = module_path(process, module, path, 1024, 1), start = 0;
    if (!n || n >= 1024) return n ? reject(122) : 0;
    for (unsigned i = 0; i < n; ++i)
        if (path[i] == '\\') start = i + 1;
    unsigned i = 0;
    for (; i + 1 < cap && start + i < n; ++i) out[i] = path[start + i];
    out[i] = 0;
    return i;
}
