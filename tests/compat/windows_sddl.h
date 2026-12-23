// SPDX-License-Identifier: MIT
// Inspect the self-relative binary ABI, including the distinction between
// an empty DACL, an absent DACL and an explicitly null DACL.
#pragma once
#include <stddef.h>
#include <stdint.h>

__declspec(dllimport) int __stdcall ConvertStringSecurityDescriptorToSecurityDescriptorW(
    const uint16_t *, unsigned, void **, unsigned *);
__declspec(dllimport) void *__stdcall LocalFree(void *);
__declspec(dllimport) uintptr_t __stdcall CreateMutexW(void *, int, const uint16_t *);

typedef struct {
    uint32_t length;
    void *descriptor;
    int inherit;
} TestSecurityAttributes;

__declspec(dllimport) uintptr_t __stdcall CreateSemaphoreExW(
    void *, int, int, const uint16_t *, unsigned, unsigned);
__declspec(dllimport) uintptr_t __stdcall CreateSemaphoreExA(
    void *, int, int, const char *, unsigned, unsigned);
__declspec(dllimport) uintptr_t __stdcall OpenSemaphoreW(unsigned, int, const uint16_t *);
__declspec(dllimport) uintptr_t __stdcall OpenSemaphoreA(unsigned, int, const char *);
__declspec(dllimport) int __stdcall ReleaseSemaphore(uintptr_t, int, int *);

#ifdef _WIN64
static int launch_semaphore_child(void);
#else
static int semaphore_child(void) {
    if (OpenSemaphoreW(2, 0, L"WxeRestrictedSemaphore") || GetLastError() != 5)
        return 0;
    uintptr_t h = OpenSemaphoreA(0x100000, 0, "Local\\WxeRestrictedSemaphore");
    return h && !WaitForSingleObject(h, 0) && WaitForSingleObject(h, 0) == 258 && CloseHandle(h);
}
#endif

static int test_semaphore_acl(void) {
    const unsigned full = 0x1f0003, sync = 0x100000, modify = 2;
    uintptr_t h = CreateSemaphoreExW(NULL, 5, 5, NULL, 0, full);
    if (!h || ReleaseSemaphore(h, 1, NULL) || GetLastError() != 298)
        return 261;
    for (unsigned i = 0; i < 5; ++i)
        if (WaitForSingleObject(h, 0)) return 262;
    int old = -1;
    if (WaitForSingleObject(h, 0) != 258 || ReleaseSemaphore(h, 0, NULL) ||
        GetLastError() != 87 || ReleaseSemaphore(h, 1, (int *)(uintptr_t)1) ||
        GetLastError() != 998 || !ReleaseSemaphore(h, 5, &old) || old ||
        !CloseHandle(h) || ReleaseSemaphore(h, 1, NULL) || GetLastError() != 6)
        return 263;
    if (CreateSemaphoreExW(NULL, 0, 0, NULL, 0, full) || GetLastError() != 87 ||
        CreateSemaphoreExA(NULL, 2, 1, NULL, 0, full) || GetLastError() != 87 ||
        CreateSemaphoreExW(NULL, 0, 1, NULL, 1, full) || GetLastError() != 87 ||
        CreateSemaphoreExA(NULL, 0, 1, NULL, 0, 4) || GetLastError() != 87)
        return 264;
    static const uint16_t name[] = L"Local\\WxeRestrictedSemaphore";
    TestSecurityAttributes sa;
    sa.length = sizeof sa;
    sa.inherit = 0;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(D;;0x2;;;WD)(A;;GX;;;WD)", 1, &sa.descriptor, NULL))
        return 265;
    h = CreateSemaphoreExW(&sa, 0, 1, name, 0, full);
    if (!h || LocalFree(sa.descriptor) || OpenSemaphoreW(modify, 0, name) ||
        GetLastError() != 5 || CreateMutexW(NULL, 0, name) || GetLastError() != 6)
        return 266;
    uintptr_t inherited = OpenSemaphoreW(sync, 1, name);
#ifdef _WIN64
    if (!inherited || !CloseHandle(inherited))
#else
    if (inherited || GetLastError() != 50)
#endif
        return 266;
    uintptr_t waiter = OpenSemaphoreA(sync, 0, "WxeRestrictedSemaphore");
    uintptr_t again = CreateSemaphoreExA(NULL, 5, 5, "WxeRestrictedSemaphore", 0, sync);
    if (!waiter || !again || GetLastError() != 183 || WaitForSingleObject(again, 0) != 258 ||
        ReleaseSemaphore(waiter, 1, NULL) || GetLastError() != 5 ||
        !ReleaseSemaphore(h, 1, &old) || old || ReleaseSemaphore(h, 1, NULL) ||
        GetLastError() != 298 || WaitForSingleObject(waiter, 0) ||
        WaitForSingleObject(again, 0) != 258)
        return 267;
#ifdef _WIN64
    uintptr_t self = GetCurrentProcess(), reduced = 0, elevated = 0;
    if (!DuplicateHandle(self, h, self, &reduced, modify, 0, 0) ||
        WaitForSingleObject(reduced, 0) != UINT32_MAX || GetLastError() != 5 ||
        DuplicateHandle(self, reduced, self, &elevated, full, 0, 0) || GetLastError() != 5 ||
        !ReleaseSemaphore(reduced, 1, NULL) || WaitForSingleObject(again, 0) ||
        !CloseHandle(reduced) || !ReleaseSemaphore(h, 1, NULL) ||
        !launch_semaphore_child() || WaitForSingleObject(again, 0) != 258)
        return 268;
#endif
    if (!CloseHandle(again) || !CloseHandle(waiter) || !CloseHandle(h) ||
        OpenSemaphoreW(sync, 0, name) || GetLastError() != 2)
        return 269;
    return 0;
}

static int test_mutex_acl(void) {
    static const uint16_t name[] = L"WxeRestrictedMutex";
    TestSecurityAttributes sa;
    sa.length = sizeof sa;
    sa.inherit = 0;
    const unsigned sync = 0x100000, full = 0x1f0001;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(D;;0x1;;;WD)(A;OI;GX;;;WD)", 1, &sa.descriptor, NULL))
        return 252;
    uintptr_t creator = CreateMutexW(&sa, 1, name);
    if (!creator || !ReleaseMutex(creator))
        return 252;
    // The kernel must retain its own ACL after the source changes or is
    // freed. Passing a new descriptor cannot replace one on an open name.
    ((uint32_t *)sa.descriptor)[4] = 0;
    if (CreateMutexW(&sa, 0, name) || GetLastError() != 5 || LocalFree(sa.descriptor) ||
        OpenMutexW(1, 0, name) || GetLastError() != 5 ||
        OpenMutexW(full, 0, name) || GetLastError() != 5)
        return 252;
    uintptr_t other = OpenMutexW(0x20000000, 0, name); // GENERIC_EXECUTE
    uintptr_t again = CreateMutexExW(NULL, name, 0, sync);
    if (!other || !again || GetLastError() != 183 || !CloseHandle(creator) ||
        WaitForSingleObject(other, 0) || !ReleaseMutex(other) ||
        !CloseHandle(again) || !CloseHandle(other) ||
        OpenMutexW(sync, 0, name) || GetLastError() != 2)
        return 253;

    static const struct {
        const uint16_t *text;
        int allowed;
    } cases[] = {
        {L"D:", 0}, {L"D:NO_ACCESS_CONTROL", 1},
        {L"D:(D;;GX;;;WD)(A;;GA;;;WD)", 0}, {L"D:(A;;GX;;;WD)(D;;GA;;;WD)", 1},
        {L"D:(A;IO;GA;;;WD)", 0}, {L"D:(A;;GA;;;S-1-22-1-4294967295)", 0},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof *cases; ++i) {
        if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(cases[i].text, 1, &sa.descriptor, NULL))
            return 254;
        creator = CreateMutexExW(&sa, name, 0, full);
        if (!creator)
            return 254;
        other = OpenMutexW(sync, 0, name);
        if (!!other != cases[i].allowed || (other ? !CloseHandle(other) : GetLastError() != 5) ||
            !CloseHandle(creator))
            return 254;

        // The same ACL in a native-width absolute SECURITY_DESCRIPTOR must
        // produce the same result after the caller frees the backing bytes.
        uint32_t *relative = sa.descriptor;
        struct {
            uint32_t header;
            void *owner, *group, *sacl, *dacl;
        } absolute;
        absolute.header = 1;
        absolute.owner = absolute.group = absolute.sacl = NULL;
        absolute.dacl = relative[4] ? (void *)((uint8_t *)relative + relative[4]) : NULL;
        sa.descriptor = &absolute;
        if (absolute.dacl && (CreateMutexW(&sa, 0, name) || GetLastError() != 1338))
            return 255;
        absolute.header = 0x00040001;
        creator = CreateMutexW(&sa, 0, name);
        if (!creator || LocalFree(relative))
            return 254;
        other = OpenMutexW(sync, 0, name);
        if (!!other != cases[i].allowed || (other ? !CloseHandle(other) : GetLastError() != 5) ||
            !CloseHandle(creator))
            return 254;
    }

    static uint32_t malformed[] = {0x80040001, 0, 0, 0, 20, 0x00080002, 1};
    malformed[4] = 20;
    sa.descriptor = malformed;
    if (CreateMutexW(&sa, 0, name) || GetLastError() != 1336)
        return 255;
    malformed[4] = 3;
    if (CreateMutexW(&sa, 0, name) || GetLastError() != 1338)
        return 255;
    sa.descriptor = NULL;
    sa.inherit = 1;
    other = CreateMutexW(&sa, 0, name);
#ifdef _WIN64
    if (!other || !CloseHandle(other)) // PE32 has no inheritable mutexes yet.
#else
    if (other || GetLastError() != 50)
#endif
        return 255;
    return 0;
}

static int test_sddl(void) {
    void *result;
    unsigned n;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(A;OI;GA;;;LS)(A;OI;GA;;;BA)(A;OI;GA;;;LA)(A;OI;GR;;;BG)(A;OI;GR;;;AU)"
            L"(A;OI;0x00100000;;;AU)(A;OI;0x00100000;;;BG)", 1, &result, &n) ||
        !result || n != 184)
        return 247;
    const uint32_t *d = result;
    if (d[0] != 0x80040001 || d[1] || d[2] || d[3] || d[4] != 20 ||
        d[5] != 0x00a40002 || d[6] != 7 || d[7] != 0x00140100 || d[8] != 0x10000000 ||
        d[9] != 0x101 || d[10] != 0x05000000 || d[11] != 19 || d[12] != 0x00180100 ||
        d[14] != 0x201 || d[16] != 32 || d[17] != 544 || d[21] != 0x16000000 ||
        d[22] != 1 || d[23] || d[25] != 0x80000000 || d[29] != 546 || d[34] != 11 ||
        d[36] != 0x100000 || d[41] != 0x100000 || d[45] != 546)
        return 248;
    TestSecurityAttributes attrs;
    attrs.length = sizeof attrs;
    attrs.descriptor = result;
    attrs.inherit = 0;
    uintptr_t mutex = CreateMutexW(&attrs, 0, L"WxeSddlMutex");
    if (!mutex || LocalFree(result) || WaitForSingleObject(mutex, 0) ||
        !ReleaseMutex(mutex) || !CloseHandle(mutex))
        return 248;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"O:SYG:BAD:PAI(D;;GW;;;S-1-5-7)S:(ML;OICI;NW;;;LW)", 1, &result, &n) ||
        !result || n != 104)
        return 249;
    d = result;
    if (d[0] != 0x94140001 || d[1] != 20 || d[2] != 32 || d[3] != 76 || d[4] != 48 ||
        d[7] != 18 || d[11] != 544 || d[14] != 0x00140001 || d[15] != 0x40000000 ||
        d[18] != 7 || d[21] != 0x00140311 || d[22] != 1 || d[25] != 4096 || LocalFree(result))
        return 249;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:", 1, &result, &n) ||
        n != 28 || ((uint32_t *)result)[4] != 20 || ((uint32_t *)result)[6] || LocalFree(result) ||
        !ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:NO_ACCESS_CONTROL", 1, &result, &n) ||
        n != 20 || ((uint32_t *)result)[0] != 0x80040001 || ((uint32_t *)result)[4] || LocalFree(result) ||
        !ConvertStringSecurityDescriptorToSecurityDescriptorW(L"O:S-1-0x123456789abc-4294967295", 1, &result, NULL))
        return 250;
    d = result;
    if (d[0] != 0x80000001 || d[4] || d[5] != 0x34120101 || d[6] != 0xbc9a7856 ||
        d[7] != UINT32_MAX || LocalFree(result))
        return 250;
    static const struct {
        const uint16_t *text;
        unsigned revision, error;
    } invalid[] = {
        {NULL, 1, 87}, {L"D:", 2, 1305}, {L"D:(OA;;GA;;;SY)", 1, 50}, {L"O:XX", 1, 1332},
        {L"D:(A;ZZ;FA;;;AU)", 1, 1336}, {L"D:(A;;0x100000000;;;AU)", 1, 1336},
        {L"D:(A;;GA;;;SY", 1, 1336}, {L"O:S-1-5-4294967296", 1, 1337}, {L"D:D:", 1, 1338},
        {L"O:S-1-0x1000000000000-1", 1, 1337}, {L"S:(ML;;NW;;;S-1-0x100000000010-1)", 1, 1336}
    };
    for (unsigned i = 0; i < sizeof invalid / sizeof *invalid; ++i) {
        result = &n;
        n = 1;
        if (ConvertStringSecurityDescriptorToSecurityDescriptorW(
                invalid[i].text, invalid[i].revision, &result, &n) ||
            result || n || GetLastError() != invalid[i].error)
            return 251;
    }
    int mutex_status = test_mutex_acl();
    return mutex_status ? mutex_status : test_semaphore_acl();
}
