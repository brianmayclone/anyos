// SPDX-License-Identifier: MIT
// PE64 API checks only. The AMD ICD and a graphics device are not required.
#include <stddef.h>
#include <stdint.h>

typedef uintptr_t H;
typedef unsigned U;
typedef uint16_t W;
#define API __declspec(dllimport)
API _Noreturn void ExitProcess(U);
API H GetModuleHandleA(const char *);
API H LoadLibraryA(const char *);
API void *GetProcAddress(H, const char *);
API U GetLastError(void);
API void SetLastError(U);
API int VirtualFree(void *, size_t, U);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int CloseHandle(H);
API int FlushFileBuffers(H);
API int WriteFile(H, const void *, U, U *, void *);
API int GetFileInformationByHandleEx(H, U, void *, U);
API int DeleteFileW(const W *);
API U GetFinalPathNameByHandleW(H, W *, U, U);

typedef U (*Final)(H, char *, U, U);
typedef H (*ById)(H, const void *, U, U, void *, U);
typedef void *(*Allocate)(H, void *, size_t, U, U, void *, U);
typedef U (*Sequential)(void *);

static U identity(H file, ById by_id) {
    U written;
    if (!WriteFile(file, "x", 1, &written, NULL) || written != 1) return 40;
    // exFAT assigns the cluster ID when the first buffered write is committed.
    if (!FlushFileBuffers(file)) return 46;
    uint64_t info[3], again[3];
    SetLastError(0);
    if (!GetFileInformationByHandleEx(file, 18, info, sizeof info))
        return GetLastError() == 50 ? 0 : 41; // FileIdInfo is available on exFAT.
    struct { U size, type; uint64_t id[2]; } desc = {24, 0, {info[1], 0}};
    desc.id[0] ^= 1;
    if (by_id(file, &desc, 0x80000000u, 7, NULL, 0) != UINTPTR_MAX || GetLastError() != 50)
        return 45;
    desc.id[0] ^= 1;
    H copy = by_id(file, &desc, 0x80000000u, 7, NULL, 0);
    if (copy == UINTPTR_MAX) return 1000 + GetLastError();
    if (!copy || copy == file) return 42;
    int ok = GetFileInformationByHandleEx(copy, 18, again, sizeof again);
    if (!CloseHandle(copy) || !ok) return 43;
    for (U i = 0; i < 3; ++i)
        if (info[i] != again[i]) return 44;
    return 0;
}

static U paths(H file, Final final, ById by_id) {
    W wide[260];
    char path[261];
    U n = GetFinalPathNameByHandleW(file, wide, 260, 0);
    if (!n || n >= 260 || wide[n] != 0) return 10;
    if (final(file, NULL, 0, 0) != n + 1) return 11;
    path[0] = '!';
    if (final(file, path, n, 0) != n + 1 || path[0] != '!') return 12;
    path[n] = path[n + 1] = '!';
    if (final(file, path, n + 1, 0) != n || path[n + 1] != '!') return 13;
    for (U i = 0; i <= n; ++i)
        if ((unsigned char)path[i] != wide[i]) return 14;
    if (GetFinalPathNameByHandleW(file, wide, 260, 3) || GetLastError() != 87) return 15;
    SetLastError(0);
    if (final(file, path, 260, 3) || GetLastError() != 87) return 16;
    SetLastError(0);
    if (by_id(file, NULL, 0, 7, NULL, 0) != UINTPTR_MAX || GetLastError() != 87) return 17;
    return identity(file, by_id);
}

static U memory(Allocate allocate) {
    // NULL process, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE.
    volatile uint8_t *p = allocate(0, NULL, 4096, 0x3000, 4, NULL, 0);
    if (!p) return 20;
    p[0] = 17;
    p[4095] = 42;
    int ok = p[0] == 17 && p[4095] == 42;
    if (!VirtualFree((void *)p, 0, 0x8000) || !ok) return 21;
    SetLastError(0);
    if (allocate(0, NULL, 4096, 0x3000, 0x40, NULL, 0) || !GetLastError()) return 22;
    SetLastError(0);
    if (allocate(0, NULL, 4096, 0x3000, 4, NULL, 1) || GetLastError() != 87) return 23;
    // MemExtendedParameterAddressRequirements, inclusive upper bound.
    uintptr_t req[3] = {0x200000000ULL, 0x23fffffffULL, 0x200000};
    struct { uint64_t type; uintptr_t value; } param = {1, (uintptr_t)req};
    void *block = allocate(UINTPTR_MAX, NULL, 4096, 0x3000, 4, &param, 1);
    if (!block) return 24;
    uintptr_t a = (uintptr_t)block;
    if (!VirtualFree(block, 0, 0x8000) || a < req[0] || a > req[1] - 4095 ||
        a % req[2]) return 25;
    req[1] = 0x240000000ULL;
    SetLastError(0);
    if (allocate(0, NULL, 4096, 0x3000, 4, &param, 1) || GetLastError() != 87) return 26;
    req[1] = 0x23fffffffULL;
    req[2] = 0x30000;
    SetLastError(0);
    if (allocate(0, NULL, 4096, 0x3000, 4, &param, 1) || GetLastError() != 87) return 27;
    return 0;
}

static U uuids(Sequential create) {
    _Alignas(8) uint8_t id[2][16];
    for (U i = 0; i < 2; ++i) {
        U status = create(id[i]);
        if (status != 0 && status != 1824) return 30; // RPC_S_UUID_LOCAL_ONLY
        if ((id[i][7] >> 4) != 1 || (id[i][8] & 0xc0) != 0x80) return 31;
    }
    if (!(id[0][10] & 1)) return 32;
    for (U i = 8; i < 16; ++i)
        if (id[0][i] != id[1][i]) return 33;
    uint64_t a, b;
    __builtin_memcpy(&a, id[0], 8);
    __builtin_memcpy(&b, id[1], 8);
    return b > a ? 0 : 34;
}

void mainCRTStartup(void) {
    H kernel = GetModuleHandleA("kernel32.dll"), rpc = LoadLibraryA("rpcrt4.dll");
    if (!kernel || !rpc) ExitProcess(1);
    Final final = GetProcAddress(kernel, "GetFinalPathNameByHandleA");
    ById by_id = GetProcAddress(kernel, "OpenFileById");
    Allocate allocate = GetProcAddress(kernel, "VirtualAlloc2FromApp");
    Sequential create = GetProcAddress(rpc, "UuidCreateSequential");
    // Report all missing names together, in bit order of the four queries.
    U missing = (!final) | (!by_id << 1) | (!allocate << 2) | (!create << 3);
    if (missing) ExitProcess(64 + missing);

    H mem = LoadLibraryA("api-ms-win-core-memory-l1-1-6.dll");
    H loader = LoadLibraryA("api-ms-win-core-libraryloader-l1-2-0.dll");
    if (!mem || !(allocate = GetProcAddress(mem, "VirtualAlloc2FromApp"))) ExitProcess(4);
    if (!loader || !GetProcAddress(loader, "LoadStringA")) ExitProcess(5);
    void *(*get)(U) = GetProcAddress(kernel, "FlsGetValue2");
    U (*alloc)(void *) = GetProcAddress(kernel, "FlsAlloc");
    int (*set)(U, void *) = GetProcAddress(kernel, "FlsSetValue");
    int (*release)(U) = GetProcAddress(kernel, "FlsFree");
    if (!get || !alloc || !set || !release) ExitProcess(6);
    U slot = alloc(NULL);
    if (slot == ~0u || !set(slot, &slot)) ExitProcess(7);
    SetLastError(1234);
    if (get(slot) != &slot || GetLastError() != 1234 || !release(slot)) ExitProcess(8);
    U result = memory(allocate);
    if (result) ExitProcess(result);
    static const W path[] = L"C:\\Users\\Public\\amd-icd-probe.tmp";
    H file = CreateFileW(path, 0xc0000000u, 7, NULL, 1, 0x80, 0); // CREATE_NEW
    if (file == UINTPTR_MAX) ExitProcess(2);
    result = paths(file, final, by_id);
    int closed = CloseHandle(file);
    if (!DeleteFileW(path) || !closed) ExitProcess(3);

    if (!result) result = uuids(create);
    ExitProcess(result);
}
