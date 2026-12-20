// SPDX-License-Identifier: MIT
// Synthetic desktop package query. Exit 42 denotes an ordinary unpackaged launch.
#include <stdint.h>
typedef uint16_t Unit;
typedef unsigned U32;
typedef struct {
    U32 reserved, architecture;
    uint64_t version;
    const Unit *name, *publisher, *resource, *publisher_id;
} Id;
__declspec(dllimport) int GetCurrentPackageId(U32 *, void *);
__declspec(dllimport) int GetCurrentPackageFamilyName(U32 *, Unit *);
__declspec(dllimport) int GetCurrentPackageFullName(U32 *, Unit *);
__declspec(dllimport) int GetCurrentApplicationUserModelId(U32 *, Unit *);
__declspec(dllimport) void ExitProcess(U32);
static int same(const Unit *x, const Unit *y) {
    if (!x || !y) return 0;
    while (*x && *x == *y) ++x, ++y;
    return *x == *y;
}
static int check(int (*api)(U32 *, Unit *), const Unit *expected) {
    Unit buffer[150];
    buffer[0] = 123;
    U32 size = 0, need = 1;
    while (expected[need - 1]) ++need;
    if (api(&size, 0) != 122 || size != need) return 0;
    --size;
    return api(&size, buffer) == 122 && size == need && buffer[0] == 123 &&
           !api(&size, buffer) && size == need && same(buffer, expected);
}
void mainCRTStartup(void) {
    union { Id id; unsigned char bytes[400]; } result;
    U32 size = 0;
    int status = GetCurrentPackageId(&size, 0);
    if (status == 15700 && !size) {
        if (GetCurrentPackageFullName(&size, 0) != 15700 ||
            GetCurrentPackageFamilyName(&size, 0) != 15700 ||
            GetCurrentApplicationUserModelId(&size, 0) != 15700 || size)
            ExitProcess(1);
        ExitProcess(42);
    }
    if (status != 122 || size > sizeof result || size < sizeof(Id) ||
        GetCurrentPackageId(&size, &result)) ExitProcess(2);
    Id *id = &result.id;
    if (id->reserved || id->architecture != 9 || id->version != 0x1000200030004ULL ||
        !same(id->name, L"Example.App") || !same(id->publisher, L"CN=Example") ||
        !same(id->resource, L"") || !same(id->publisher_id, L"s2ne61n4j7kre"))
        ExitProcess(3);
    if (!check(GetCurrentPackageFamilyName, L"Example.App_s2ne61n4j7kre")) ExitProcess(4);
    if (!check(GetCurrentPackageFullName, L"Example.App_1.2.3.4_x64__s2ne61n4j7kre")) ExitProcess(5);
    if (!check(GetCurrentApplicationUserModelId, L"Example.App_s2ne61n4j7kre!Demo")) ExitProcess(6);
    ExitProcess(0);
}
