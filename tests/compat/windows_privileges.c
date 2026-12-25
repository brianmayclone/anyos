// SPDX-License-Identifier: MIT
// Names of privileges, and which ones the token of the process has enabled.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
typedef uint32_t U;
typedef uint16_t W;
API void ExitProcess(U);
API U GetLastError(void);
API uintptr_t GetCurrentProcess(void);
API int CloseHandle(uintptr_t);
API int OpenProcessToken(uintptr_t, U, uintptr_t *);
API int LookupPrivilegeValueW(const W *, const W *, U *);
API int LookupPrivilegeNameW(const W *, const U *, W *, U *);
API int LookupPrivilegeNameA(const char *, const U *, char *, U *);
API int PrivilegeCheck(uintptr_t, U *, int *);
#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)

static U run(void) {
    static const W debug[] = u"SeDebugPrivilege", notify[] = u"SeChangeNotifyPrivilege";
    U a[2], b[2], n = 3;
    W name[40];
    char narrow[40];
    CHECK(LookupPrivilegeValueW(0, debug, a) && a[0] == 20 && !a[1] && LookupPrivilegeValueW(0, notify, b) && b[0] == 23);
    CHECK(!LookupPrivilegeNameW(0, a, name, &n) && GetLastError() == 122 && n == 17);
    CHECK(LookupPrivilegeNameW(0, a, name, &n) && n == 16 && !name[16]);
    for (U i = 0; i < 16; ++i) CHECK(name[i] == debug[i]);
    n = 40;
    CHECK(LookupPrivilegeNameA(0, b, narrow, &n) && n == 23 && !narrow[23] && narrow[2] == 'C');
    U odd[2] = {99, 0};
    CHECK(!LookupPrivilegeNameW(0, odd, name, &n) && GetLastError() == 1313);
    uintptr_t token;
    int has = 7;
    CHECK(OpenProcessToken(GetCurrentProcess(), 8, &token));
    U one[] = {1, 1, 23, 0, 0};
    CHECK(PrivilegeCheck(token, one, &has) && has == 1 && one[4] == 0x80000000);
    U other[] = {1, 1, 7, 0, 0}; // SeTcbPrivilege, which no administrator has
    CHECK(PrivilegeCheck(token, other, &has) && !has && !other[4]);
    U both[] = {2, 1, 23, 0, 0, 7, 0, 0};
    CHECK(PrivilegeCheck(token, both, &has) && !has);
    both[1] = 0;
    CHECK(PrivilegeCheck(token, both, &has) && has == 1);
    CHECK(CloseHandle(token) && !PrivilegeCheck(token, one, &has) && GetLastError() == 6);
    return 0;
}
void mainCRTStartup(void) { ExitProcess(run()); }
