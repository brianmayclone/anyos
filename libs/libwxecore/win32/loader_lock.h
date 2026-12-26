// SPDX-License-Identifier: MIT
// Win64 user-mode loader serialization spans dependency callbacks, TLS
// initializers and DllMain. Kernel mapping itself has a separate short lock.
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
DISPATCH_IMPORT uintptr_t WxeLoadLibraryA(const char *);
// The upper half of the flags holds the default directories, if any were set.
DISPATCH_IMPORT uintptr_t WxeLoadLibraryW(const u16 *, uintptr_t, uint64_t);
DISPATCH_IMPORT int WxeFreeLibrary(uintptr_t);

static struct {
    u32 owner, depth;
    uintptr_t sequence, cookies[256];
} modules;

// Some Win64 clients inspect PEB.LoaderLock.OwningThread directly. Publish
// the observable critical-section fields while the actual loader lock is
// owned. Older WXE kernels do not allocate this record.
static void publish_loader_lock(u32 tid, u32 depth) {
    const uint8_t *peb = RtlGetCurrentPeb();
    if (!peb) return;
    uint8_t *cs = *(uint8_t *const *)(peb + 0x110);
    if (!cs) return;
    __atomic_store_n((u32 *)(cs + 8), depth ? UINT32_MAX - 1 : UINT32_MAX, __ATOMIC_RELAXED);
    __atomic_store_n((u32 *)(cs + 12), depth, __ATOMIC_RELAXED);
    __atomic_store_n((uintptr_t *)(cs + 16), depth ? tid : 0, __ATOMIC_RELEASE);
    // The lock itself, see EnterCriticalSection in msvcrt.asm. Somebody who
    // sleeps there looks again by itself after a moment.
    __atomic_store_n((u32 *)(cs + 24), depth != 0, __ATOMIC_SEQ_CST);
}

u32 WIN(LdrLockLoaderLock, 12) LdrLockLoaderLock(u32 flags, u32 *state, uintptr_t *cookie) {
    if (state) *state = 0;
    if (cookie) *cookie = 0;
    if (flags & ~3u) return 0xc00000ef;
    if ((flags & 2) && !state) return 0xc00000f0;
    if (!cookie) return 0xc00000f1;
    u32 tid = GetCurrentThreadId();
    if (!tid) return 0xc0000001;
    while (__atomic_load_n(&modules.owner, __ATOMIC_ACQUIRE) != tid) {
        u32 expected = 0;
        if (__atomic_compare_exchange_n(&modules.owner, &expected, tid, 0,
                                         __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            break;
        if (flags & 2) {
            *state = 2;
            return 0;
        }
        Sleep(1);
    }
    if (modules.depth == sizeof modules.cookies / sizeof modules.cookies[0])
        return 0xc000009a;
    if (!++modules.sequence) ++modules.sequence;
    *cookie = modules.cookies[modules.depth++] = modules.sequence;
    publish_loader_lock(tid, modules.depth);
    if (state) *state = 1;
    return 0;
}

u32 WIN(LdrUnlockLoaderLock, 8) LdrUnlockLoaderLock(u32 flags, uintptr_t cookie) {
    if (flags & ~1u) return 0xc00000ef;
    if (!cookie) return 0;
    u32 tid = GetCurrentThreadId();
    if (!tid || __atomic_load_n(&modules.owner, __ATOMIC_ACQUIRE) != tid ||
        !modules.depth || modules.cookies[modules.depth - 1] != cookie)
        return 0xc00000f0;
    publish_loader_lock(tid, --modules.depth);
    if (!modules.depth) __atomic_store_n(&modules.owner, 0, __ATOMIC_RELEASE);
    return 0;
}

DISPATCH_IMPORT u32 GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT u32 GetFileAttributesW(const u16 *);
DISPATCH_IMPORT u32 GetModuleFileNameW(uintptr_t, u16 *, u32);

// Only explicitly selected locations are searched. A relative directory is
// resolved once, before publication under the same lock as LoadLibrary.
static u16 dll_directory[1024];
static u32 directory_length;
int WIN(SetDllDirectoryW, 4) SetDllDirectoryW(const u16 *name) {
    u16 path[1024];
    u32 n = 0;
    if (name && *name) {
        n = GetFullPathNameW(name, 1024, path, NULL);
        if (!n || n >= 1024) {
            SetLastError(n ? 206 : 87);
            return 0;
        }
    }
    uintptr_t cookie;
    if (LdrLockLoaderLock(0, NULL, &cookie)) {
        SetLastError(8);
        return 0;
    }
    for (u32 i = 0; i < n; ++i) dll_directory[i] = path[i];
    directory_length = n;
    LdrUnlockLoaderLock(0, cookie);
    return 1;
}

u32 WIN(GetDllDirectoryW, 8) GetDllDirectoryW(u32 cap, u16 *out) {
    uintptr_t cookie;
    if (LdrLockLoaderLock(0, NULL, &cookie)) {
        SetLastError(8);
        return 0;
    }
    u32 n = directory_length;
    if (out && cap > n) {
        for (u32 i = 0; i < n; ++i) out[i] = dll_directory[i];
        out[n] = 0;
    } else {
        ++n; // The space it needs
    }
    LdrUnlockLoaderLock(0, cookie);
    SetLastError(0);
    return n;
}

int WIN(SetDllDirectoryA, 4) SetDllDirectoryA(const char *name) {
    u16 path[1024];
    if (!name || !*name) return SetDllDirectoryW(NULL);
    if (!MultiByteToWideChar(0, 0, name, -1, path, 1024)) return 0;
    return SetDllDirectoryW(path);
}

// LOAD_LIBRARY_SEARCH_*: what LoadLibrary searches without own flags, and
// the directories of AddDllDirectory. The cookie is the place in the table.
enum { SEARCH_USER = 0x400, SEARCH_DEFAULT = 0x1000, SEARCH_ALL = 0x1f00, SEARCH_DIRECTORIES = 0x1e00, ADDED = 16 };
static u32 default_directories;
static struct {
    u32 length;
    u16 path[520];
} added[ADDED];

int WIN(SetDefaultDllDirectories, 4) SetDefaultDllDirectories(u32 flags) {
    uintptr_t cookie;
    if (!flags || (flags & ~(u32)SEARCH_DIRECTORIES) || LdrLockLoaderLock(0, NULL, &cookie)) {
        SetLastError(87);
        return 0;
    }
    default_directories = flags;
    LdrUnlockLoaderLock(0, cookie);
    return 1;
}

WIN(AddDllDirectory, 4) void *AddDllDirectory(const u16 *name) {
    u32 n = 0;
    while (name && n < 520 && name[n]) ++n;
    // Only an absolute path is accepted.
    if (n < 3 || n == 520 || !((name[1] == ':' && name[2] == '\\') || (name[0] == '\\' && name[1] == '\\'))) {
        SetLastError(87);
        return NULL;
    }
    u32 attributes = GetFileAttributesW(name);
    if (attributes == UINT32_MAX || !(attributes & 16)) {
        SetLastError(2);
        return NULL;
    }
    uintptr_t cookie;
    if (LdrLockLoaderLock(0, NULL, &cookie)) {
        SetLastError(8);
        return NULL;
    }
    u32 at = 0;
    while (at < ADDED && added[at].length) ++at;
    if (at < ADDED) {
        for (u32 i = 0; i < n; ++i) added[at].path[i] = name[i];
        added[at].length = n;
    }
    LdrUnlockLoaderLock(0, cookie);
    if (at < ADDED) return &added[at];
    SetLastError(8);
    return NULL;
}

int WIN(RemoveDllDirectory, 4) RemoveDllDirectory(void *entry) {
    uintptr_t cookie;
    if (LdrLockLoaderLock(0, NULL, &cookie)) {
        SetLastError(8);
        return 0;
    }
    int found = 0;
    for (u32 i = 0; i < ADDED; ++i)
        if (entry == &added[i] && added[i].length) {
            added[i].length = 0;
            found = 1;
        }
    LdrUnlockLoaderLock(0, cookie);
    if (!found) SetLastError(87);
    return found;
}

static __declspec(noinline) uintptr_t directory_load(unsigned op, const void *name, const u16 *directory, u32 n) {
    u16 full[1280];
    for (u32 i = 0; i < n; ++i) full[i] = directory[i];
    if (full[n - 1] != '\\') full[n++] = '\\';
    if (!op) {
        if (!MultiByteToWideChar(0, 0, name, -1, full + n, 256)) return 0;
    } else {
        const u16 *src = name;
        u32 i = 0;
        for (; i < 256 && src[i]; ++i) full[n + i] = src[i];
        if (i == 256) return 0;
        full[n + i] = 0;
    }
    if (!full[n]) return 0;
    for (u32 i = n; full[i]; ++i)
        if (full[i] == ':' || full[i] == '/' || full[i] == '\\') return 0;
    // Also supply the selected directory for imports of this provider.
    // DLL_LOAD_DIR | APPLICATION_DIR | SYSTEM32. The path is absolute.
    return WxeLoadLibraryW(full, 0, 0xb00);
}

// MicrosoftSignedOnly: outside of System32 the kernel only maps files whose
// signature was checked here. A library they need has to be loaded first.
enum { HASH_ERROR = 577, APPROVED = 0x80000000u };
int wxe_microsoft_file(const u16 *);
int wxe_protected_file(const u16 *); // signed to run as a protected process
static __declspec(noinline) uintptr_t approved_load(const u16 *name, uintptr_t file, u32 flags, u32 chosen) {
    u16 full[1280];
    u32 n = 0, bare = 1;
    for (u32 i = 0; name[i]; ++i) bare &= name[i] != ':' && name[i] != '/' && name[i] != '\\';
    if (bare) { // It was found beside the program.
        n = GetModuleFileNameW(0, full, 1024);
        while (n && full[n - 1] != '\\') --n;
    }
    u32 i = 0;
    for (; name[i] && n + i < 1279; ++i) full[n + i] = name[i];
    full[n + i] = 0;
    if (name[i] || !wxe_microsoft_file(full)) return 0;
    return WxeLoadLibraryW(full, file, flags | (uint64_t)(chosen | APPROVED) << 32);
}

// Files that are only read, resource.c. Of a bare name, a loaded module comes
// first, then the usual search for a file.
enum { AS_DATA = 0x62 };
uintptr_t wxe_open_datafile(const void *, int, u32);
int wxe_close_datafile(uintptr_t);
DISPATCH_IMPORT uintptr_t GetModuleHandleW(const u16 *);
u32 __stdcall SearchPathW(const u16 *, const u16 *, const u16 *, u32, u16 *, u16 **);
static __declspec(noinline) uintptr_t data_load(const u16 *name, u32 flags) {
    u16 full[1024];
    int bare = 1;
    for (u32 i = 0; name[i]; ++i) bare &= name[i] != ':' && name[i] != '/' && name[i] != '\\';
    if (bare && GetModuleHandleW(name)) return WxeLoadLibraryW(name, 0, 0);
    const u32 n = SearchPathW(NULL, name, L".dll", 1024, full, NULL);
    if (n && n < 1024) return wxe_open_datafile(full, 1, flags);
    SetLastError(n ? 206 : 2);
    return 0;
}

static uintptr_t library_operation(unsigned op, const void *name, uintptr_t file, u32 flags) {
    uintptr_t cookie;
    if (LdrLockLoaderLock(0, NULL, &cookie)) {
        SetLastError(8);
        return 0;
    }
    if (op == 2 ? file & 3 : op == 1 && name && (flags & AS_DATA)) {
        uintptr_t done = op == 2 ? (uintptr_t)wxe_close_datafile(file) : data_load(name, flags);
        u32 code = GetLastError();
        LdrUnlockLoaderLock(0, cookie);
        SetLastError(code);
        return done;
    }
    // Own search flags replace the default of the process.
    u32 chosen = flags & SEARCH_ALL ? 0 : default_directories;
    static u16 wide[1024]; // The lock is held.
    if (!op && chosen && name && MultiByteToWideChar(0, 0, name, -1, wide, 1024)) {
        op = 1;
        name = wide;
    }
    uintptr_t result = op == 0 ? WxeLoadLibraryA(name)
                     : op == 1 ? WxeLoadLibraryW(name, file, flags | ((uint64_t)chosen << 32))
                               : (uintptr_t)WxeFreeLibrary(file);
    u32 error = GetLastError();
    if (!result && error == HASH_ERROR && op == 1 && name) {
        result = approved_load(name, file, flags, chosen);
        error = result ? GetLastError() : HASH_ERROR;
    }
    // Give system and application providers priority. Never redirect a
    // failed explicit path or a request with restricted loader flags.
    u32 search = flags & SEARCH_ALL ? flags : chosen;
    int user = (search & (SEARCH_USER | SEARCH_DEFAULT)) != 0;
    if (!result && error == 126 && op < 2 && !file && name && directory_length && (search ? user : !flags)) {
        result = directory_load(op, name, dll_directory, directory_length);
        if (result) error = GetLastError();
    }
    for (u32 i = 0; !result && error == 126 && op < 2 && !file && name && user && i < ADDED; ++i)
        if (added[i].length) {
            result = directory_load(op, name, added[i].path, added[i].length);
            if (result) error = GetLastError();
        }
    LdrUnlockLoaderLock(0, cookie);
    SetLastError(error);
    return result;
}

WIN(WxeLockedLoadA, 4) uintptr_t WxeLockedLoadA(const char *name) {
    return library_operation(0, name, 0, 0);
}
WIN(WxeLockedLoadW, 4) uintptr_t WxeLockedLoadW(const u16 *name) {
    return library_operation(1, name, 0, 0);
}
WIN(WxeLockedLoadExW, 12) uintptr_t WxeLockedLoadExW(const u16 *name, uintptr_t file, u32 flags) {
    // LOAD_WITH_ALTERED_SEARCH_PATH does not go with directories to search.
    if (file || (flags & 8 && flags & SEARCH_ALL)) {
        SetLastError(87);
        return 0;
    }
    return library_operation(1, name, file, flags);
}
WIN(WxeLockedFree, 4) int WxeLockedFree(uintptr_t module) {
    return (int)library_operation(2, NULL, module, 0);
}

// Both startup imports and bare-name LoadLibrary searches in Win64 WXE
// already prefer System32. That loader invariant cannot be switched off.
// Do not report other mitigation flags unless the loader enforces them.
enum { DEP_POLICY = 0, ASLR_POLICY = 1, OPTIONS_MASK = 5, EXTENSION_POINT_POLICY = 6,
       IMAGE_LOAD_POLICY = 10, DYNAMIC_CODE_POLICY = 2, STRICT_HANDLE_POLICY = 3, SIGNATURE_POLICY = 8, PREFER_SYSTEM32_IMAGES = 4 };
// What holds for every PE32+ process: pages without execute rights never
// run, allocations start at a random address, nothing loads AppInit or hook
// DLLs into it. CreateProcess accepts exactly these creation options.
const uint64_t wxe_mitigation_options[2] = {
    1 | 1ull << 16 | 1ull << 32 | 1ull << 60, // DEP, bottom-up ASLR, extension points, System32 first
    2ull << 28,                                // USER_SHADOW_STACKS_ALWAYS_OFF
};
extern u32 wxe_strict_handles; // dispatcher.c
// Rules that the kernel keeps for this process, see kernel restrict.rs.
DISPATCH_IMPORT uint64_t WxeRestrict(u32, uintptr_t, uint64_t);
static u32 kernel_rule(u32 kind) {
    return kind == DYNAMIC_CODE_POLICY ? 1 : kind == SIGNATURE_POLICY ? 2 : 0;
}
static int constant_policy(u32 kind) {
    return kind == IMAGE_LOAD_POLICY ? PREFER_SYSTEM32_IMAGES
         : kind == DEP_POLICY || kind == ASLR_POLICY || kind == EXTENSION_POINT_POLICY;
}
int WIN(GetProcessMitigationPolicy, 16)
GetProcessMitigationPolicy(uintptr_t process, u32 kind, u32 *state, size_t bytes) {
    int fits = kind == OPTIONS_MASK ? bytes == 8 || bytes == 16
                                    : bytes == (kind == DEP_POLICY ? 8 : sizeof *state);
    if (process != UINTPTR_MAX || !state || !fits) {
        SetLastError(87);
        return 0;
    }
    if (kind == OPTIONS_MASK) {
        for (size_t i = 0; i < bytes / 8; ++i) {
            state[2 * i] = (u32)wxe_mitigation_options[i];
            state[2 * i + 1] = (u32)(wxe_mitigation_options[i] >> 32);
        }
        return 1;
    }
    if (kind == STRICT_HANDLE_POLICY) {
        *state = __atomic_load_n(&wxe_strict_handles, __ATOMIC_RELAXED);
        return 1;
    }
    if (kernel_rule(kind)) {
        *state = (WxeRestrict(15, 0, 0) & kernel_rule(kind)) != 0;
        return 1;
    }
    if (!constant_policy(kind)) {
        SetLastError(50);
        return 0;
    }
    *state = (u32)constant_policy(kind);
    if (kind == DEP_POLICY) state[1] = 1; // Permanent
    return 1;
}
int WIN(SetProcessMitigationPolicy, 12)
SetProcessMitigationPolicy(u32 kind, const u32 *state, size_t bytes) {
    if (!state || bytes != (kind == DEP_POLICY ? 8 : sizeof *state)) {
        SetLastError(87);
        return 0;
    }
    if (kind == STRICT_HANDLE_POLICY) {
        // Raise and keep raising. The second needs the first, and nobody
        // can turn them off again.
        u32 now = __atomic_load_n(&wxe_strict_handles, __ATOMIC_RELAXED);
        if ((*state & ~3u) || *state == 2 || (now & ~*state)) {
            SetLastError(*state & ~3u || *state == 2 ? 87 : 5);
            return 0;
        }
        __atomic_fetch_or(&wxe_strict_handles, *state, __ATOMIC_RELAXED);
        return 1;
    }
    if (kernel_rule(kind)) {
        // Only ProhibitDynamicCode and MicrosoftSignedOnly, without the
        // exceptions for threads and remote processes.
        if (*state > 1) {
            SetLastError(50);
            return 0;
        }
        uint64_t now = WxeRestrict(15, 0, *state ? kernel_rule(kind) : 0);
        if (!*state && (now & kernel_rule(kind))) {
            SetLastError(5);
            return 0;
        }
        return now != 0;
    }
    u32 always = (u32)constant_policy(kind);
    if (!always || (*state & ~always)) {
        SetLastError(50);
        return 0;
    }
    if (!(*state & always)) {
        SetLastError(5);
        return 0;
    }
    return 1;
}
