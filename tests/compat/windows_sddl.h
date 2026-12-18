// SPDX-License-Identifier: MIT
// Inspect the self-relative binary ABI, including the distinction between
// an empty DACL, an absent DACL and an explicitly null DACL.
#pragma once
#include <stddef.h>
#include <stdint.h>

__declspec(dllimport) int __stdcall ConvertStringSecurityDescriptorToSecurityDescriptorW(
    const uint16_t *, unsigned, void **, unsigned *);
__declspec(dllimport) void *__stdcall LocalFree(void *);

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
        d[36] != 0x100000 || d[41] != 0x100000 || d[45] != 546 || LocalFree(result))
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
    return 0;
}
