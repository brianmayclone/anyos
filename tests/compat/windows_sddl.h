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
        if (!creator || LocalFree(sa.descriptor))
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
    if (CreateMutexW(&sa, 0, name) || GetLastError() != 50)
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
    return test_mutex_acl();
}
