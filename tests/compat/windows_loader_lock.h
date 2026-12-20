// SPDX-License-Identifier: MIT
typedef struct {
    unsigned (*lock)(unsigned, unsigned *, uintptr_t *);
    unsigned (*unlock)(unsigned, uintptr_t);
    int (*release)(uintptr_t);
    uintptr_t begin, busy, cookie;
} LoaderProbe;

static unsigned loader_probe_worker(void *arg) {
    LoaderProbe *p = arg;
    if (WaitForSingleObject(p->begin, 5000)) return 1;
    unsigned state = 0;
    uintptr_t key = 123;
    if (p->lock(2, &state, &key) || state != 2 || key ||
        p->unlock(0, p->cookie) != 0xc00000f0 || !SetEvent(p->busy))
        return 2;
    uintptr_t image = LoadLibraryA("userenv.dll");
    return !image || !p->release(image);
}

static int loader_owner(unsigned depth) {
    uintptr_t peb;
    __asm__("movq %%gs:0x60, %0" : "=r"(peb));
    const uint8_t *cs = *(const uint8_t **)(peb + 0x110);
    return cs && *(const unsigned *)(cs + 12) == depth &&
           *(const uintptr_t *)(cs + 16) == (depth ? GetCurrentThreadId() : 0);
}

static void test_loader_lock(void) {
    uintptr_t module = GetModuleHandleA("ntdll.dll");
    uintptr_t kernel = GetModuleHandleA("kernel32.dll");
    int (*select_a)(const char *) = GetProcAddress(kernel, "SetDllDirectoryA");
    int (*select_w)(const Unit *) = GetProcAddress(kernel, "SetDllDirectoryW");
    if (!select_a || !select_w || !select_a("bin64") || LoadLibraryA("wxe_missing_probe.dll") ||
        GetLastError() != 126 || !select_w(L"") || !select_a(NULL))
        ExitProcess(2613);
    LoaderProbe p;
    p.lock = GetProcAddress(module, "LdrLockLoaderLock");
    p.unlock = GetProcAddress(module, "LdrUnlockLoaderLock");
    p.release = GetProcAddress(GetModuleHandleA("kernel32.dll"), "FreeLibrary");
    p.begin = CreateEventExW(NULL, NULL, 0, 0x100002);
    p.busy = CreateEventExW(NULL, NULL, 0, 0x100002);
    unsigned id, code, state;
    uintptr_t thread = CreateThread(NULL, 0, loader_probe_worker, &p, 0, &id);
    if (!p.lock || !p.unlock || !p.release || !p.begin || !p.busy || !thread ||
        p.lock(4, NULL, &p.cookie) != 0xc00000ef ||
        p.lock(2, NULL, &p.cookie) != 0xc00000f0 ||
        p.lock(0, NULL, NULL) != 0xc00000f1 || p.lock(0, NULL, &p.cookie) || !p.cookie)
        ExitProcess(2610);
    uintptr_t nested;
    if (!loader_owner(1) || p.lock(2, &state, &nested) || state != 1 || !nested || !loader_owner(2) ||
        p.unlock(0, p.cookie) != 0xc00000f0 || p.unlock(0, nested) || !loader_owner(1) ||
        !SetEvent(p.begin) || WaitForSingleObject(p.busy, 5000) ||
        WaitForSingleObject(thread, 25) != 258) ExitProcess(2611);
    uintptr_t image = LoadLibraryA("userenv.dll");
    if (!image || !p.release(image) || p.unlock(0, p.cookie) || p.unlock(0, 0) ||
        WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) || code ||
        !loader_owner(0) || !CloseHandle(thread) || !CloseHandle(p.begin) || !CloseHandle(p.busy))
        ExitProcess(2612);
}
