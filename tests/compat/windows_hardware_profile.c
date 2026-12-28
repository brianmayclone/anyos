// SPDX-License-Identifier: MIT
// Hardware profile, NetBIOS and descriptors in ANSI, PE32 and PE32+.
// The exit code names the failed line.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <nb30.h>
#include <sddl.h>
#include <aclapi.h>

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

int main(void) {
    HW_PROFILE_INFOA a, again;
    HW_PROFILE_INFOW w;
    memset(&a, 0xff, sizeof a);
    CHECK(GetCurrentHwProfileA(&a) && GetCurrentHwProfileW(&w) && GetCurrentHwProfileA(&again));
    CHECK(strlen(a.szHwProfileGuid) == HW_PROFILE_GUIDLEN - 1 && a.szHwProfileGuid[0] == '{');
    CHECK(!strcmp(a.szHwProfileGuid, again.szHwProfileGuid));
    for (int i = 0; i < HW_PROFILE_GUIDLEN; ++i) CHECK(a.szHwProfileGuid[i] == (char)w.szHwProfileGuid[i]);
    CHECK(strlen(a.szHwProfileName) < MAX_PROFILE_LEN && a.dwDockInfo == w.dwDockInfo && a.dwDockInfo & 3);
    CHECK(!GetCurrentHwProfileA(NULL) && GetLastError() == ERROR_INVALID_PARAMETER);

    LANA_ENUM lana = {.length = 77};
    NCB ncb = {.ncb_command = NCBENUM, .ncb_buffer = (UCHAR *)&lana, .ncb_length = sizeof lana};
    CHECK(Netbios(&ncb) == NRC_GOODRET && lana.length <= MAX_LANA);
    if (!lana.length) {
        ncb = (NCB){.ncb_command = NCBRESET};
        CHECK(Netbios(&ncb) == NRC_BRIDGE && ncb.ncb_retcode == NRC_BRIDGE);
    }

    void *first, *second;
    ULONG n, m;
    CHECK(ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;GA;;;WD)", SDDL_REVISION_1, &first, &n));
    CHECK(ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;GA;;;WD)", SDDL_REVISION_1, &second, &m));
    CHECK(n == m && !memcmp(first, second, n) && IsValidSecurityDescriptor(first));
    CHECK(!LocalFree(first) && !LocalFree(second));
    CHECK(!ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(\xe4)", SDDL_REVISION_1, &first, NULL) && !first);

    EXPLICIT_ACCESSW e;
    BuildExplicitAccessWithNameW(&e, L"CURRENT_USER", GENERIC_READ, SET_ACCESS, NO_INHERITANCE);
    CHECK(e.grfAccessPermissions == GENERIC_READ && e.grfAccessMode == SET_ACCESS && !e.grfInheritance);
    CHECK(e.Trustee.TrusteeForm == TRUSTEE_IS_NAME && !lstrcmpW(e.Trustee.ptstrName, L"CURRENT_USER"));
    return 0;
}
