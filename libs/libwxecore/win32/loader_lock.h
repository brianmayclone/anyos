// SPDX-License-Identifier: MIT
// Win64 user-mode loader serialization spans dependency callbacks, TLS
// initializers and DllMain. Kernel mapping itself has a separate short lock.
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
DISPATCH_IMPORT uintptr_t WxeLoadLibraryA(const char *);
DISPATCH_IMPORT uintptr_t WxeLoadLibraryW(const u16 *, uintptr_t, u32);
DISPATCH_IMPORT int WxeFreeLibrary(uintptr_t);

static struct {
    u32 owner, depth;
    uintptr_t sequence, cookies[256];
} modules;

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
    if (!--modules.depth) __atomic_store_n(&modules.owner, 0, __ATOMIC_RELEASE);
    return 0;
}

static uintptr_t library_operation(unsigned op, const void *name, uintptr_t file, u32 flags) {
    uintptr_t cookie;
    if (LdrLockLoaderLock(0, NULL, &cookie)) {
        SetLastError(8);
        return 0;
    }
    uintptr_t result = op == 0 ? WxeLoadLibraryA(name)
                     : op == 1 ? WxeLoadLibraryW(name, file, flags)
                               : (uintptr_t)WxeFreeLibrary(file);
    u32 error = GetLastError();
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
    return library_operation(1, name, file, flags);
}
WIN(WxeLockedFree, 4) int WxeLockedFree(uintptr_t module) {
    return (int)library_operation(2, NULL, module, 0);
}
