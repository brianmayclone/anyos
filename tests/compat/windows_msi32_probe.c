// SPDX-License-Identifier: MIT
// Linux i386 test with in-memory package, file handles and worker pipes.
// clang -target i386-linux-gnu -nostdlib -static -ffreestanding -fshort-wchar \
//   -fms-extensions -fno-stack-protector -fno-pie -ffunction-sections -fdata-sections \
//   -Wl,--gc-sections -Wno-ignored-attributes -Wno-ignored-pragmas -D_M_IX86=600 \
//   -Os tests/compat/windows_msi32_probe.c -o /tmp/msi-test && /tmp/msi-test
#include "../../libs/libwxecore/msi.c"

// Defer the worker entry to exercise either completion order deterministically.
static ActionThread pending;
static void *pending_arg, *values[4];
static void (API *callbacks[4])(void *);
static unsigned current = 1, unloaded, fail_start, fls_used;
uintptr_t API CreateThread(const unsigned *attrs, uintptr_t stack, ActionThread proc,
                           void *arg, unsigned flags, unsigned *tid) {
    if (fail_start || pending || attrs || stack || flags || tid) return 0;
    pending = proc;
    pending_arg = arg;
    return 7;
}
int API FreeLibrary(uintptr_t h) {
    if (h != 42 || db_lock) __builtin_trap();
    ++unloaded;
    return 1;
}
void *API GetProcAddress(uintptr_t h, const char *name) { __builtin_trap(); }
unsigned API GetCurrentThreadId(void) { return current; }
unsigned API FlsAlloc(void (API *callback)(void *)) {
    for (unsigned i = 1; i < 4; ++i) {
        if (fls_used & (1u << i)) continue;
        fls_used |= 1u << i;
        callbacks[i] = callback;
        return i;
    }
    return UINT32_MAX;
}
int API FlsFree(unsigned id) {
    fls_used &= ~(1u << id);
    callbacks[id] = NULL;
    return 1;
}
void *API FlsGetValue(unsigned id) { return values[id]; }
int API FlsSetValue(unsigned id, void *value) { values[id] = value; return 1; }
int API SetFilePointerEx(uintptr_t h, int64_t delta, int64_t *pos, unsigned mode) { __builtin_trap(); }
unsigned API GetEnvironmentVariableW(const Unit *key, Unit *out, unsigned n) { __builtin_trap(); }
int API WideCharToMultiByte(unsigned cp, unsigned flags, const Unit *s, int n, char *out,
                            int cap, const char *fallback, int *used) { __builtin_trap(); }

static unsigned made, live, refused, fail_alloc, reads, length, offset, pipes, closed, starts;
static Byte memory[24][20000], sent[20000];
static const Byte *reply;
static unsigned reply_size;
static char too_many[8194];
uintptr_t API GetProcessHeap(void) { return 1; }
void *API HeapAlloc(uintptr_t heap, unsigned flags, size_t n) {
    if (++made == fail_alloc || n > sizeof memory[0] || made > 24)
        return NULL;
    live++;
    if (flags & 8) for (unsigned i = 0; i < n; ++i) memory[made - 1][i] = 0;
    return memory[made - 1];
}
int API HeapFree(uintptr_t heap, unsigned flags, void *p) { live--; return 1; }
int API MultiByteToWideChar(unsigned cp, unsigned flags, const char *s, int n, Unit *w, int cap) {
    if (cp || flags || n <= 0 || s[n - 1] || (w && cap < n) || refused)
        return 0;
    for (int i = 0; w && i < n; ++i)
        w[i] = (Byte)s[i] == 0x80 ? 0x20ac : (Byte)s[i];
    return n;
}
uintptr_t API CreateFileW(const Unit *file, unsigned access, unsigned share, void *sa, unsigned disposition,
                          unsigned flags, uintptr_t template) {
    return !compare(file, L"C:\\test\u20ac.msi") && access == 0x80000000 && disposition == 3 ? 9 : UINT32_MAX;
}
int API GetFileSizeEx(uintptr_t f, uint64_t *n) { *n = 512; return f == 9; }
int API CloseHandle(uintptr_t f) { closed |= 1u << f; return 1; }
int API ReadFile(uintptr_t f, void *buf, unsigned n, unsigned *got, void *ov) {
    if (n > 7) n = 7;
    if (f == 9) {
        for (unsigned i = 0; i < n; i++)
            ((Byte *)buf)[i] = reads++;
    } else {
        if (f != 5 || n > reply_size - offset) return 0;
        for (unsigned i = 0; i < n; i++)
            ((Byte *)buf)[i] = reply[offset++];
    }
    *got = n;
    return 1;
}
int API WriteFile(uintptr_t f, const void *buf, unsigned n, unsigned *got, void *ov) {
    if (n > 5) n = 5;
    if (f != 4 || n > sizeof sent - length) return 0;
    for (unsigned i = 0; i < n; ++i) sent[length++] = ((const Byte *)buf)[i];
    *got = n;
    return 1;
}
unsigned wxe_call(unsigned op, unsigned a, unsigned b, unsigned c, unsigned d) {
    if (op == 0x2a3 && b == 0x10) {
        unsigned *fds = (unsigned *)a;
        fds[0] = 3 + pipes++;
        fds[1] = 3 + pipes++;
        return 0;
    }
    if (op == 0x303 && a == 3 && b == 6) return ++starts;
    return 0;
}
void API OutputDebugStringA(const char *s) {}
unsigned API ExpandEnvironmentStringsW(const Unit *src, Unit *out, unsigned n) { return 0; }
unsigned API GetFileAttributesW(const Unit *s) { return UINT32_MAX; }
long API RegOpenKeyExW(uintptr_t h, const Unit *p, unsigned a, unsigned b, uintptr_t *out) {
    return (h == 0x80000001u && !compare(p, L"X")) ? 2 : 87;
}
long API RegCreateKeyExW(uintptr_t h, const Unit *p, unsigned a, Unit *c, unsigned b, unsigned d,
                         void *sa, uintptr_t *out, unsigned *res) { return 5; }
long API RegQueryValueExW(uintptr_t h, const Unit *n, unsigned *a, unsigned *b, void *c, unsigned *d) { return 5; }
long API RegSetValueExW(uintptr_t h, const Unit *n, unsigned a, unsigned b, const void *c, unsigned d) { return 5; }
long API RegDeleteValueW(uintptr_t h, const Unit *n) { return 5; }
long API RegCloseKey(uintptr_t h) { return 0; }
static void reset(const unsigned *response, unsigned size) {
    reply = (const Byte *)response;
    reply_size = size;
    made = offset = reads = length = pipes = closed = 0;
}

#define CHECK(c) do { if (!(c)) return 1 + (__LINE__ - 1) % 255; } while (0)
#define PACKAGE "C:\\test\x80.msi"
static unsigned API server(unsigned handle) {
    unsigned n = 8;
    Unit value[8];
    CHECK(current == 2 && !unloaded && FlsGetValue(action_slot) == (void *)handle);
    CHECK(lookup(handle, SESSION)->owner == 2 && MsiCloseHandle(handle) == 170);
    CHECK(!MsiGetPropertyW(handle, L"Flag", value, &n) && !compare(value, L"client"));
    CHECK(!MsiSetPropertyW(handle, L"Flag", L"server"));
    CHECK(MsiGetActiveDatabase(handle)); // Thread cleanup must reclaim this handle.
    return 1603; // Continue ignores the result.
}

static int async_test(int parent_first) {
    reset(NULL, 0);
    unloaded = 0;
    struct Database *db = allocate(sizeof(*db));
    struct Session *state = new_session();
    struct ActionModule *module = allocate(sizeof(*module));
    CHECK(db && state && module);
    module->module = 42;
    module->refs = 1;
    state->modules = module;
    state->props->defaults.n = 4;
    state->props->defaults.p = allocate(4);
    unsigned parent = add_slot(SESSION, db, NULL, 0);
    struct Slot *slot = lookup(parent, SESSION);
    slot->session = state;
    slot->action_running = 1;
    CHECK(!MsiSetPropertyW(parent, L"Flag", L"before"));
    unsigned baseline = live;
    fail_start = 1;
    CHECK(start_async(parent, module, server) == ACTION_FAILED);
    fail_start = 0;
    CHECK(!pending && module->refs == 1 && db->refs == 1 && state->props->refs == 1 && live == baseline);
    fail_alloc = made + 2; // Fail while allocating the child session.
    CHECK(start_async(parent, module, server) == NO_MEMORY);
    fail_alloc = 0;
    CHECK(!pending && module->refs == 1 && db->refs == 1 && state->props->refs == 1 && live == baseline);
    CHECK(!start_async(parent, module, server));
    slot->action_running = 0;
    CHECK(pending && module->refs == 2 && db->refs == 2 && closed == (1u << 7));
    CHECK(state->props->refs == 2);
    CHECK(!MsiSetPropertyW(parent, L"Flag", L"client"));
    if (parent_first) CHECK(!MsiCloseHandle(parent) && !unloaded);
    // A separate installation, even on the same decoded database and
    // potentially reusing the parent's slot, must not share overrides.
    unsigned other = add_slot(SESSION, db, NULL, 0);
    CHECK(other && other != parent);
    struct Session *independent = new_session();
    CHECK(independent);
    lookup(other, SESSION)->session = independent;
    CHECK(!MsiSetPropertyW(other, L"Flag", L"private"));
    current = 2;
    CHECK(pending(pending_arg) == 1603);
    pending = NULL;
    // Mirror ExitThread's FLS cleanup, also used on explicit ExitThread.
    for (unsigned i = 1; i < 4; ++i) {
        void *arg = values[i];
        values[i] = NULL;
        if (arg && callbacks[i]) callbacks[i](arg);
    }
    current = 1;
    CHECK(fls_used == (1u << action_slot));
    unsigned size = 8;
    Unit text[8];
    CHECK(!MsiGetPropertyW(other, L"Flag", text, &size) && !compare(text, L"private"));
    CHECK(!MsiCloseHandle(other));
    if (!parent_first) {
        unsigned n = 8;
        Unit value[8];
        CHECK(!unloaded && module->refs == 1 && db->refs == 1);
        CHECK(state->props->refs == 1 && state->props->revision == 3);
        CHECK(!MsiGetPropertyW(parent, L"Flag", value, &n) && !compare(value, L"server"));
        CHECK(!MsiCloseHandle(parent));
    }
    CHECK(unloaded == 1 && !live);
    return 0;
}

static int test(void) {
    uintptr_t owner = 42;
    CHECK(MsiSetInternalUI(2, &owner) == 1 && !owner);
    CHECK(!MsiSetInternalUI(6, &owner) && !owner);
    CHECK(MsiSetInternalUI(0, &owner) == 2 && owner == 42);
    CHECK(MsiSetInternalUI(1, NULL) == 2);
    CHECK(MsiInstallProductA(NULL, NULL) == 87 && MsiInstallProductA("", NULL) == 87);
    CHECK(MsiInstallProductA("missing", NULL) == 1619 && !live);
    refused = 1;
    CHECK(MsiInstallProductA(PACKAGE, NULL) == 1113 && !live);
    refused = 0;
    for (fail_alloc = 1; fail_alloc <= 3; fail_alloc++) {
        reset(NULL, 0);
        CHECK(MsiInstallProductA(PACKAGE, "X=1") == 8 && !live);
    }
    fail_alloc = 0;
    reset(NULL, 0);
    for (unsigned i = 0; i < 8193; i++) too_many[i] = 'a';
    CHECK(MsiInstallProductA(PACKAGE, too_many) == 1639 && !live && !starts);
    const unsigned cancelled[] = {1602};
    reset(cancelled, sizeof cancelled);
    CHECK(MsiInstallProductA(PACKAGE, "X=\x80") == 1602);
    CHECK(length == 526 && u32(sent) == 0x30001 && u32(sent + 4) == 512);
    for (unsigned i = 0; i < 512; i++) CHECK(sent[8 + i] == (Byte)i);
    CHECK(u16(sent + 520) == 'X' && u16(sent + 522) == '=' && u16(sent + 524) == 0x20ac);
    CHECK(!live && closed == 0x278 && starts == 1);
    const unsigned success[] = {0};
    reset(success, sizeof success);
    too_many[8192] = 0;
    CHECK(!MsiInstallProductA(PACKAGE, too_many) && !live);
    CHECK(length == 520 + 16384 && u32(sent) == 0x20000001);
    const unsigned reg[] = {REG_QUERY, 1, 1, 1, 0x590058, 1620};
    reset(reg, sizeof reg);
    CHECK(MsiInstallProductA(PACKAGE, NULL) == 1620 && length == 532);
    CHECK(u32(sent + 520) == 2 && !live);
    const unsigned deferred[] = {0x52564736, 1025, 1, 1, 0x590058, 1603};
    reset(deferred, sizeof deferred);
    CHECK(MsiInstallProductA(PACKAGE, NULL) == 1603 && length == 528);
    // Invalid synthetic MSI fails decoding before either action can run.
    CHECK(u32(sent + 520) == 1620 && !u32(sent + 524) && !live);
    const unsigned early[] = {0x52564735, 1, 1, 0x590058, 1603};
    reset(early, sizeof early);
    CHECK(MsiInstallProductA(PACKAGE, NULL) == 1601 && length == 520 && !live);
    reset(early, 8);
    CHECK(MsiInstallProductA(PACKAGE, NULL) == 1601 && !live && closed == 0x278);
    // Reopening a cached product can query both a RegLocator and a
    // DrLocator before the worker returns the validated package path.
    static const Unit code[] = L"{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}";
    static const unsigned search[11 + 64] = {
        REG_QUERY, 1, 1, 1, 0x590058,
        LOCATE, 0, 2, 0, 0x3a0043,
        0, 0x785c3a43, 0x69736d2e // C:\x.msi
    };
    Unit path[256];
    reset(search, sizeof search);
    CHECK(!local_package(code, path) && !compare(path, L"C:\\x.msi"));
    CHECK(length == 70 && u32(sent) == 3 && u32(sent + 4) == 38);
    CHECK(u32(sent + 46) == 2 && u32(sent + 58) == 2 && u32(sent + 62) == 1);
    CHECK(offset == sizeof search && !live && closed == 0x78);
    // Deny mutation requests before consuming their headers or data.
    for (unsigned op = REG_PUBLISH; op <= REG_REMOVE; ++op) {
        const unsigned change[] = {op, 1, 1, 1, 0x590058, 1, 2, 0};
        reset(change, sizeof change);
        CHECK(local_package(code, path) == 1601 && offset == 4 && length == 46 && !live && closed == 0x78);
    }
    return 0;
}
__attribute__((force_align_arg_pointer)) void _start(void) {
    int code = test();
    if (!code) code = async_test(0);
    if (!code) code = async_test(1);
    __asm__ volatile ("int $0x80" :: "a"(1), "b"(code) : "memory");
    __builtin_unreachable();
}
