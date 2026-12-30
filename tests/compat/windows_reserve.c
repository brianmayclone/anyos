// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint64_t H;
typedef struct { void *base, *allocation; U initial, pad; H size; U state, protection, kind, tail; } Info;
#define API __declspec(dllimport)
API U GetLastError(void);
API int SetThreadStackGuarantee(U *);
API H GetProcessHeap(void);
API void *HeapAlloc(H, U, H);
API H HeapSize(H, U, const void *);
API int HeapFree(H, U, void *);
API void *VirtualAlloc(void *, H, U, U);
API U DiscardVirtualMemory(void *, H);
API H CreateFileMappingW(H, void *, U, U, U, const uint16_t *);
API void *MapViewOfFile(H, U, U, U, H);
API int UnmapViewOfFile(void *);
API int CloseHandle(H);
API int DuplicateHandle(H, H, H, H *, U, int, U);
typedef struct { H base; U flags, padding; H size; } SectionInfo;
API U NtQuerySection(H, U, SectionInfo *, H, H *);
API U ZwQuerySection(H, U, SectionInfo *, H, H *);
API int VirtualFree(void *, H, U);
API int IsBadReadPtr(const void *, H);
API int IsBadWritePtr(void *, H);
API int VirtualProtect(void *, H, U, U *);
API H VirtualQuery(void *, Info *, H);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    Info info;
    unsigned char *p = VirtualAlloc(0, 65536, 0x2000, 1);
    if (!p || ((H)p & 65535) || VirtualQuery(p, &info, sizeof info) != sizeof info ||
        info.size != 65536 || info.state != 0x2000 || info.protection || info.initial != 1)
        ExitProcess(1);
    if (VirtualAlloc(p, 8192, 0x1000, 4) != p || p[0] || p[8191])
        ExitProcess(2);
    if (IsBadReadPtr(0, 0) || IsBadWritePtr(0, 0) ||
        !IsBadReadPtr(0, 1) || !IsBadWritePtr((void *)~(H)0, 2) ||
        IsBadReadPtr(p + 1, 8191) || IsBadWritePtr(p + 1, 8191) ||
        !IsBadReadPtr(p + 1, 8192) || !IsBadWritePtr(p + 1, 8192))
        ExitProcess(15);
    p[0] = 37;
    p[8191] = 42;
    if (VirtualAlloc(p + 5, 8192, 0x1000, 4) != p || p[0] != 37 || p[8191] != 42 ||
        p[8192] || !VirtualQuery(p, &info, sizeof info) || info.size != 12288 ||
        info.state != 0x1000 || info.protection != 4 || info.allocation != p)
        ExitProcess(3);
    if (!VirtualQuery(p + 12288, &info, sizeof info) || info.state != 0x2000 ||
        info.size != 65536 - 12288 || VirtualAlloc(p + 61440, 4097, 0x1000, 4))
        ExitProcess(4);
    if (VirtualFree(p + 4096, 0, 0x8000) || VirtualFree(p, 4096, 0x8000) ||
        !VirtualFree(p, 0, 0x8000) || VirtualFree(p, 0, 0x8000) ||
        VirtualAlloc(p, 4096, 0x1000, 4))
        ExitProcess(5);
    // Change only write access on a private code page. Do not modify code.
    void *code = (void *)mainCRTStartup;
    static U data;
    U old;
    if (!VirtualProtect(code, 1, 0x40, &old) || old != 0x20 ||
        !VirtualQuery(code, &info, sizeof info) || info.protection != 0x40)
        ExitProcess(6);
    if (!VirtualProtect(code, 1, 0x20, &old) || old != 0x40 ||
        !VirtualQuery(code, &info, sizeof info) || info.protection != 0x20)
        ExitProcess(7);
    if (IsBadReadPtr(code, 1) || !IsBadWritePtr(code, 1) ||
        IsBadReadPtr(&info, sizeof info) || IsBadWritePtr(&data, sizeof data))
        ExitProcess(16);
    if (!VirtualProtect(&data, 1, 0x40, &old) || !VirtualProtect(&data, 1, old, &old) || old != 0x40 ||
        VirtualProtect(code, ~(H)0, 0x40, &old) ||
        !VirtualQuery(&data, &info, sizeof info) || info.protection != 4)
        ExitProcess(8);
    // A released range remains queryable. A later uncommitted reservation
    // terminates the gap even though it has no populated page-table leaves.
    unsigned char *first = VirtualAlloc(0, 65536, 0x2000, 4);
    unsigned char *next = VirtualAlloc(0, 65536, 0x2000, 4);
    if (!first || !next || (H)next <= (H)first || !VirtualFree(first, 0, 0x8000))
        ExitProcess(9);
    if (VirtualQuery(first + 4159, &info, sizeof info) != sizeof info ||
        info.base != first + 4096 || info.allocation || info.initial || info.kind ||
        info.state != 0x10000 || info.size != (H)next - (H)first - 4096)
        ExitProcess(10);
    if (VirtualQuery(first, &info, sizeof info - 1) ||
        VirtualQuery((void *)~(H)0, &info, sizeof info) || !VirtualFree(next, 0, 0x8000))
        ExitProcess(11);
    // Exercise placement and page metadata, never execute a probe buffer.
    unsigned char *fixed = VirtualAlloc(first + 1, 65535, 0x3000, 0x40);
    if (fixed != first || fixed[0] || fixed[65535] || !VirtualQuery(fixed, &info, sizeof info) ||
        info.base != first || info.size != 65536 || info.initial != 0x40 ||
        info.state != 0x1000 || info.protection != 0x40)
        ExitProcess(12);
    fixed[0] = 45;
    if (!VirtualProtect(fixed, 4096, 0x20, &old) || old != 0x40 ||
        !IsBadWritePtr(fixed, 1) || !VirtualProtect(fixed, 4096, 0x40, &old) ||
        old != 0x20 || IsBadWritePtr(fixed, 1) || fixed[0] != 45)
        ExitProcess(20);
    if (VirtualAlloc(first, 65536, 0x3000, 4) || VirtualAlloc(code, 1, 0x3000, 4) ||
        VirtualAlloc((void *)(1ull << 47), 65536, 0x3000, 4) || fixed[0] != 45)
        ExitProcess(13);
    if (!VirtualFree(first, 0, 0x8000) ||
        VirtualAlloc(first, 65536, 0x2000, 4) != first ||
        VirtualAlloc(first, 65536, 0x2000, 4) ||
        VirtualAlloc(first, 4096, 0x1000, 4) != first || first[0] ||
        !VirtualFree(first, 0, 0x8000))
        ExitProcess(14);
    // Lazy RX pages and resident protection transitions in a private
    // reservation. Check permissions and contents without executing data.
    p = VirtualAlloc(0, 65536, 0x2000, 1);
    if (!p || VirtualAlloc(p, 12288, 0x1000, 0x20) != p ||
        !VirtualQuery(p, &info, sizeof info) || info.size != 12288 ||
        info.initial != 1 || info.protection != 0x20 || p[4096] ||
        !IsBadWritePtr(p + 4096, 1) || IsBadReadPtr(p + 4096, 1))
        ExitProcess(17);
    if (!VirtualProtect(p + 4097, 1, 4, &old) || old != 0x20 ||
        !VirtualQuery(p, &info, sizeof info) || info.size != 4096 || info.protection != 0x20 ||
        !VirtualQuery(p + 4096, &info, sizeof info) || info.size != 4096 || info.protection != 4 ||
        IsBadWritePtr(p + 4096, 1) || !IsBadWritePtr(p + 8192, 1))
        ExitProcess(18);
    p[4096] = 123;
    if (VirtualProtect(p, 12289, 4, &old) || !VirtualProtect(p, 4096, 0x40, &old) || old != 0x20 ||
        IsBadWritePtr(p, 1) || !VirtualProtect(p, 4096, 0x20, &old) || old != 0x40 ||
        !VirtualProtect(p + 4096, 4096, 0x20, &old) || old != 4 ||
        !IsBadWritePtr(p + 4096, 1) || p[4096] != 123 ||
        !VirtualQuery(p, &info, sizeof info) || info.size != 12288 || info.protection != 0x20 ||
        VirtualAlloc(p, 12288, 0x1000, 4) != p || IsBadWritePtr(p + 4096, 1) ||
        VirtualAlloc(p, 12288, 0x1000, 0x20) != p || !IsBadWritePtr(p + 4096, 1) ||
        p[4096] != 123 || !VirtualFree(p, 0, 0x8000))
        ExitProcess(19);
    // Keep the reservation and resident neighbors when a range straddles
    // two pages. Recommits must not expose the old contents or permissions.
    p = VirtualAlloc(0, 16384, 0x3000, 4);
    if (!p)
        ExitProcess(21);
    p[0] = 9;
    p[8191] = 37;
    p[8192] = 42;
    p[12288] = 10;
    if (!VirtualProtect(p + 4096, 8192, 0x20, &old) ||
        VirtualFree(p + 4096, 0, 0x4000) || VirtualFree(p + 12288, 4097, 0x4000) ||
        VirtualFree(p + 4096, ~(H)0, 0x4000) || p[8191] != 37 || p[8192] != 42 ||
        !VirtualFree(p + 8191, 2, 0x4000) || !VirtualFree(p + 4096, 8192, 0x4000) ||
        !VirtualQuery(p + 4096, &info, sizeof info) || info.state != 0x2000 ||
        info.size != 8192 || info.allocation != p || info.protection ||
        !IsBadReadPtr(p + 4096, 1) || !IsBadReadPtr(p + 8192, 1) ||
        p[0] != 9 || p[12288] != 10)
        ExitProcess(22);
    if (VirtualAlloc(p + 4096, 8192, 0x1000, 4) != p + 4096 ||
        p[8191] || p[8192] || IsBadWritePtr(p + 8192, 1) ||
        !VirtualFree(p, 0, 0x4000) || !VirtualQuery(p, &info, sizeof info) ||
        info.state != 0x2000 || info.size != 16384 || !VirtualFree(p, 0, 0x8000))
        ExitProcess(23);
    // Discard the middle pages, without decommitting or making them writable.
    p = VirtualAlloc(0, 16384, 0x3000, 4);
    if (!p) ExitProcess(24);
    p[0] = 9;
    p[8191] = 37;
    p[8192] = 42;
    p[12288] = 10;
    if (!VirtualProtect(p + 4096, 8192, 2, &old) ||
        VirtualAlloc(p, 0, 0x80000, 4) || VirtualAlloc(p, 1, 0x81000, 4) ||
        VirtualAlloc(p + 8191, 2, 0x80000, 4) != p + 4096 ||
        !VirtualQuery(p + 4096, &info, sizeof info) || info.state != 0x1000 ||
        info.protection != 2 || info.size != 8192 || !IsBadWritePtr(p + 4096, 1) ||
        p[8191] || p[8192] || p[0] != 9 || p[12288] != 10 ||
        !VirtualFree(p, 0, 0x8000)) ExitProcess(25);
    // Reset a large sparse reservation as Chromium does: what is only reserved
    // stays that way, and nothing outside the range or the reservation changes.
    p = VirtualAlloc(0, 1ull << 33, 0x2000, 1);
    if (!p || !VirtualAlloc(p, 8192, 0x1000, 4) || !VirtualAlloc(p + (1ull << 32), 4096, 0x1000, 4)) ExitProcess(63);
    p[0] = 6;
    p[4096] = 7;
    p[1ull << 32] = 8;
    if (VirtualAlloc(p + 4096, (1ull << 33) - 4096, 0x80000, 4) != p + 4096 || p[0] != 6 || p[4096] || p[1ull << 32] ||
        !VirtualQuery(p + 8192, &info, sizeof info) || info.state != 0x2000 ||
        VirtualAlloc(p + 4096, 1ull << 33, 0x80000, 4) || !VirtualFree(p, 0, 0x8000)) ExitProcess(64);
    p = VirtualAlloc(0, 16384, 0x3000, 4);
    if (!p) ExitProcess(26);
    p[0] = 3;
    p[4096] = 4;
    p[8192] = 5;
    p[12288] = 6;
    if (!DiscardVirtualMemory(p, 0) || !DiscardVirtualMemory(p+1, 4096) ||
        !DiscardVirtualMemory(p, 4095) || !DiscardVirtualMemory(p+12288, 8192) ||
        !VirtualProtect(p+8192, 4096, 2, &old) || !DiscardVirtualMemory(p+4096, 8192) ||
        !DiscardVirtualMemory(p+8192, 4096) || p[4096] != 4 || p[8192] != 5)
        ExitProcess(27);
    if (DiscardVirtualMemory(p+4096, 4096) || p[4096] || p[0] != 3 || p[8192] != 5 ||
        p[12288] != 6 || !VirtualQuery(p+4096, &info, sizeof info) ||
        info.state != 0x1000 || info.protection != 4 || info.allocation != p)
        ExitProcess(28);
    p[4096] = 7;
    if (!VirtualFree(p, 0, 0x8000)) ExitProcess(29);
    H section = CreateFileMappingW(~(H)0, 0, 4, 0, 4096, 0);
    if (!section || !(p = MapViewOfFile(section, 2, 0, 0, 4096))) ExitProcess(30);
    SectionInfo section_info = {0};
    H returned = 0, reduced = 0;
    if (NtQuerySection(section, 0, &section_info, sizeof section_info, &returned) ||
        returned != 24 || section_info.flags != 0x08000000 || section_info.base ||
        section_info.size != 4096 ||
        NtQuerySection(section, 1, &section_info, 24, 0) != 0xc0000003 ||
        NtQuerySection(section, 0, &section_info, 23, 0) != 0xc0000004 ||
        NtQuerySection(0, 0, &section_info, 24, 0) != 0xc0000008 ||
        NtQuerySection(section, 0, 0, 24, 0) != 0xc0000005)
        ExitProcess(32);
    if (!DuplicateHandle(~(H)0, section, ~(H)0, &reduced, 4, 0, 0) ||
        NtQuerySection(reduced, 0, &section_info, 24, 0) != 0xc0000022 || !CloseHandle(reduced))
        ExitProcess(33);
    // A native Win64 handle survives a signed 32-bit IPC field, including
    // slot zero. Truncating to a bare slot index must not alias an object.
    if ((H)(int32_t)section != section ||
        !DuplicateHandle(~(H)0, section, ~(H)0, &reduced, 7, 0, 0) ||
        (H)(int32_t)reduced != reduced ||
        NtQuerySection((H)(int32_t)reduced, 0, &section_info, 24, 0) ||
        NtQuerySection(reduced & 0xfff, 0, &section_info, 24, 0) != 0xc0000008 ||
        !CloseHandle((H)(int32_t)reduced))
        ExitProcess(35);
    p[0] = 8;
    if (!DiscardVirtualMemory(p, 4096) || p[0] != 8 || !UnmapViewOfFile(p) ||
        !CloseHandle(section)) ExitProcess(31);
    section = CreateFileMappingW(~(H)0, 0, 0x04000004, 0, 65536, 0);
    if (!section || ZwQuerySection(section, 0, &section_info, 24, 0) ||
        section_info.flags != 0x04000000 || section_info.size != 65536 ||
        !CloseHandle(section)) ExitProcess(34);
    // A runtime can reserve inaccessible address space first, then request
    // the same initial code-page protection as a single reserve+commit.
    // Check metadata only. No test data is executed.
    p = VirtualAlloc(0, 0x40000, 0x2000, 1);
    if (!p || VirtualAlloc(p + 4096, 0x3b000, 0x1000, 0x40) != p + 4096 ||
        !VirtualQuery(p + 4096, &info, sizeof info) || info.size != 0x3b000 ||
        info.initial != 1 || info.protection != 0x40 || info.state != 0x1000)
        ExitProcess(36);
    if (!VirtualProtect(p + 4096, 0x3b000, 0x20, &old) || old != 0x40 ||
        VirtualAlloc(p + 4096, 4096, 0x1000, 0x40) != p + 4096 ||
        !VirtualQuery(p + 4096, &info, sizeof info) || info.protection != 0x40 || info.size != 4096 ||
        !VirtualQuery(p + 8192, &info, sizeof info) || info.protection != 0x20 ||
        !VirtualQuery(p, &info, sizeof info) || info.state != 0x2000 ||
        !VirtualFree(p, 0, 0x8000))
        ExitProcess(37);
    p = VirtualAlloc(0, 0x10000, 0x2000, 4);
    // PAGE_TARGETS_INVALID is accepted with executable protections only.
    if (!p || VirtualAlloc(p, 4096, 0x1000, 0x40000004) || VirtualAlloc(p, 4096, 0x1000, 0x40000040) != p ||
        !VirtualQuery(p, &info, sizeof info) || info.protection != 0x40 || p[0] || (p[0] = 9) != 9 ||
        VirtualAlloc(p, 4096, 0x1000, 4) != p || p[0] != 9 ||
        VirtualAlloc(p, 4096, 0x1000, 0x99) || GetLastError() != 87 || !VirtualFree(p, 0, 0x8000))
        ExitProcess(38);
    // Reserve-and-commit with PAGE_NOACCESS keeps the entire region
    // inaccessible until individual pages are granted access.
    p = VirtualAlloc(0, 0x60000, 0x3000, 1);
    if (!p || !VirtualQuery(p, &info, sizeof info) || info.state != 0x1000 ||
        info.initial != 1 || info.protection != 1 || info.size != 0x60000 ||
        !IsBadReadPtr(p, 1) || !IsBadWritePtr(p, 1))
        ExitProcess(39);
    if (!VirtualProtect(p + 4096, 4096, 4, &old) || old != 1 ||
        IsBadWritePtr(p + 4096, 1) || p[4096] || !IsBadReadPtr(p, 1) ||
        !IsBadWritePtr(p + 8192, 1)) ExitProcess(40);
    p[4096] = 77;
    // Repeated commits withdraw and restore access without losing data.
    if (VirtualAlloc(p + 4096, 4096, 0x1000, 1) != p + 4096 || !IsBadReadPtr(p + 4096, 1) ||
        VirtualAlloc(p + 4096, 4096, 0x1000, 4) != p + 4096 || p[4096] != 77 ||
        !VirtualProtect(p + 4096, 4096, 1, &old) || old != 4 || !IsBadReadPtr(p + 4096, 1) ||
        !VirtualProtect(p + 4096, 4096, 4, &old) || old != 1 || p[4096] != 77 ||
        !VirtualQuery(p + 8192, &info, sizeof info) || info.protection != 1 ||
        info.size != 0x5e000 || !VirtualFree(p, 0, 0x8000)) ExitProcess(41);
    // A null-base commit gets a fresh allocation. Check metadata, data
    // and protection transitions without executing the test buffer.
    p = VirtualAlloc(0, 4097, 0x1000, 0x40);
    if (!p || ((H)p & 65535) || !VirtualQuery(p, &info, sizeof info) ||
        info.allocation != p || info.state != 0x1000 || info.size != 8192 ||
        info.protection != 0x40 || p[4096]) ExitProcess(42);
    p[4096] = 51;
    if (!VirtualProtect(p, 8192, 0x20, &old) || old != 0x40 ||
        !IsBadWritePtr(p + 4096, 1) || p[4096] != 51 ||
        !VirtualFree(p, 0, 0x8000)) ExitProcess(43);
    // Managed runtimes query interior addresses of page-backed function tables.
    H heap = GetProcessHeap();
    p = HeapAlloc(heap, 0, 8193);
    if (!p || HeapSize(heap, 0, p) != 8193 ||
        VirtualQuery(p + 4100, &info, sizeof info) != sizeof info ||
        info.state != 0x1000 || info.kind != 0x20000 || info.protection != 4 ||
        info.initial != 4 || (H)info.allocation > (H)p ||
        (H)info.base != (((H)p + 4100) & ~(H)4095) ||
        (H)info.base + info.size < (H)p + 8193) ExitProcess(44);
    if (!HeapFree(heap, 0, p) || !VirtualQuery(p, &info, sizeof info) ||
        info.state != 0x10000) ExitProcess(45);
    U guarantee = 0;
    if (!SetThreadStackGuarantee(&guarantee) || guarantee) ExitProcess(46);
    guarantee = 4096;
    if (!SetThreadStackGuarantee(&guarantee) || guarantee ||
        !SetThreadStackGuarantee(&guarantee) || guarantee != 4096 ||
        SetThreadStackGuarantee(0) || GetLastError() != 87) ExitProcess(47);
    // A fresh four-page size class commits its first chunk only. Growing
    // beyond it must preserve the allocation and its earlier contents.
    unsigned char *blocks[65];
    blocks[0] = HeapAlloc(heap, 0, 16384);
    if (!blocks[0] || !VirtualQuery(blocks[0], &info, sizeof info) ||
        info.state != 0x1000 || info.protection != 4 || info.size > (1u << 20))
        ExitProcess(48);
    blocks[0][16383] = 77;
    void *allocation = info.allocation;
    void *next_chunk = (void *)((H)info.base + info.size);
    if (!VirtualQuery(next_chunk, &info, sizeof info) ||
        info.allocation != allocation || info.state != 0x2000)
        ExitProcess(49);
    for (U i = 1; i < 65; ++i) {
        blocks[i] = HeapAlloc(heap, 0, 16384);
        if (!blocks[i]) ExitProcess(50);
    }
    if (!VirtualQuery(next_chunk, &info, sizeof info) ||
        info.allocation != allocation || info.state != 0x1000 ||
        info.protection != 4 || blocks[0][16383] != 77)
        ExitProcess(51);
    for (U i = 0; i < 65; ++i)
        if (!HeapFree(heap, 0, blocks[i])) ExitProcess(52);
    // Script engines name addresses anywhere in the user half, also for
    // ranges larger than the memory of the computer.
    static const H far[] = {0x3a5000000000, 0x4baf41960000, 0x7ce800000000};
    for (U i = 0; i < 3; ++i) {
        unsigned char *cage = VirtualAlloc((void *)far[i], (H)32 << 30, 0x2000, 1);
        if (cage != (void *)far[i]) ExitProcess(53);
        unsigned char *last = cage + ((H)32 << 30) - 4096;
        if (VirtualAlloc(last, 4096, 0x1000, 4) != last) ExitProcess(54);
        last[4095] = 9;
        if (!VirtualQuery(last, &info, sizeof info) || info.allocation != cage || info.state != 0x1000)
            ExitProcess(55);
        if (VirtualAlloc(cage + 65536, 65536, 0x2000, 1)) ExitProcess(56);
        if (!VirtualFree(cage, 0, 0x8000)) ExitProcess(57);
    }
    if (VirtualAlloc((void *)0x800000000000, 65536, 0x2000, 1)) ExitProcess(58);
    ExitProcess(0);
}
