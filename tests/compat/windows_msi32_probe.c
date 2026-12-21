// SPDX-License-Identifier: MIT
// Linux i386 test with in-memory package, file handles and worker pipes.
// clang -target i386-linux-gnu -nostdlib -static -ffreestanding -fshort-wchar \
//   -fms-extensions -fno-stack-protector -fno-pie -ffunction-sections -fdata-sections \
//   -Wl,--gc-sections -Wno-ignored-attributes -Wno-ignored-pragmas -D_M_IX86=600 \
//   -Os tests/compat/windows_msi32_probe.c -o /tmp/msi-test && /tmp/msi-test
#include "../../libs/libwxecore/msi.c"

static unsigned made, live, refused, fail_alloc, reads, length, offset, pipes, closed, starts;
static Byte memory[4][20000], sent[20000];
static const Byte *reply;
static unsigned reply_size;
static char too_many[8194];
uintptr_t API GetProcessHeap(void) { return 1; }
void *API HeapAlloc(uintptr_t heap, unsigned flags, size_t n) {
    if (++made == fail_alloc || n > sizeof memory[0] || made > 4)
        return NULL;
    live++;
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

#define CHECK(c) do { if (!(c)) return __LINE__; } while (0)
#define PACKAGE "C:\\test\x80.msi"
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
    CHECK(u32(sent + 520) == 1603 && !u32(sent + 524) && !live);
    const unsigned early[] = {0x52564735, 1, 1, 0x590058, 1603};
    reset(early, sizeof early);
    CHECK(MsiInstallProductA(PACKAGE, NULL) == 1603 && length == 528 && !live);
    reset(early, 8);
    CHECK(MsiInstallProductA(PACKAGE, NULL) == 1601 && !live && closed == 0x278);
    return 0;
}
__attribute__((force_align_arg_pointer)) void _start(void) {
    int code = test();
    __asm__ volatile ("int $0x80" :: "a"(1), "b"(code) : "memory");
    __builtin_unreachable();
}
