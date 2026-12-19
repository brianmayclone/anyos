// SPDX-License-Identifier: MIT
// Run only on a disposable WXE profile. The scheduled action is another
// schtasks invocation which disables an independent marker task.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, H *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int CloseHandle(H);
API const W *GetCommandLineW(void);
API __declspec(noreturn) void ExitProcess(U);

static void check(W *line, U expected, U failure) {
    U startup[26] = {104};
    H info[3] = {0};
    U code = 999;
    if (!CreateProcessW(L"C:\\Windows\\System32\\schtasks.exe", line, 0, 0, 0, 0, 0, 0, startup, info))
        ExitProcess(100 + failure);
    if (WaitForSingleObject(info[0], 30000) || !GetExitCodeProcess(info[0], &code))
        ExitProcess(150 + failure);
    CloseHandle(info[0]);
    CloseHandle(info[1]);
    if (code != expected) ExitProcess(failure);
}
#define TEST(n,code,args) do { static W line[] = L"schtasks.exe " args; check(line,code,n); } while (0)
void mainCRTStartup(void) {
    const W *last = GetCommandLineW();
    while (*last) ++last;
    if (last[-1] == '1') {
        TEST(1,1,L"/change /tn \"Test\\Timer One\" /enable");
        TEST(2,0,L"/create /tn Marker /sc daily /st 23:17 /tr C:\\Windows\\System32\\schtasks.exe");
        TEST(3,0,L"/query /tn marker");
        TEST(4,1,L"/create /tn Marker /sc daily /tr C:\\Windows\\System32\\schtasks.exe");
        TEST(5,1,L"/create /tn X /sc daily /tr C:\\a.exe /ru SYSTEM");
        TEST(6,0,L"/create /tn \"Test\\Timer One\" /sc minute /tr \"C:\\Windows\\System32\\schtasks.exe /change /tn Marker /disable\"");
        TEST(7,0,L"/query /tn \"\\TEST\\TIMER ONE\"");
    } else if (last[-1] == '2') {
        TEST(8,0,L"/query /tn Marker");
        TEST(9,1,L"/run /tn Marker");
        TEST(10,0,L"/change /tn \"Test\\Timer One\" /disable");
    } else if (last[-1] == '3') {
        TEST(11,0,L"/query /tn \"Test\\Timer One\"");
        TEST(12,1,L"/run /tn \"Test\\Timer One\"");
        TEST(13,0,L"/change /tn \"Test\\Timer One\" /enable");
        TEST(14,0,L"/run /tn \"Test\\Timer One\"");
        TEST(15,0,L"/delete /f /tn \"Test\\Timer One\"");
        TEST(16,0,L"/delete /f /tn Marker");
        TEST(17,1,L"/query /tn Marker");
    } else if (last[-1] == '4') {
        TEST(18,0,L"/create /tn Second /sc daily /st 23:17 /tr C:\\Windows\\System32\\schtasks.exe");
        TEST(19,0,L"/create /tn Machine /xml C:\\Users\\Default\\schedule.xml");
        TEST(20,0,L"/query /tn Machine");
    } else if (last[-1] == '5') {
        TEST(21,1,L"/create /tn Machine /xml C:\\Users\\Default\\schedule.xml");
        TEST(22,1,L"/query /tn Machine");
    } else if (last[-1] == '6') {
        TEST(23,1,L"/run /tn Second");
        TEST(24,0,L"/query /tn Machine");
        TEST(25,0,L"/run /tn Machine");
        TEST(26,0,L"/delete /f /tn Machine");
        TEST(27,0,L"/delete /f /tn Second");
    } else if (last[-1] == '7') {
        TEST(28,1,L"/run /tn Second");
        TEST(29,1,L"/create /tn Rejected /xml C:\\Users\\Default\\other.xml");
        TEST(30,1,L"/create /tn Rejected /xml C:\\Users\\Default\\unsafe.xml");
        TEST(31,1,L"/create /tn Rejected /xml C:\\Users\\Default\\unknown.xml");
        TEST(32,1,L"/create /tn Rejected /xml C:\\Users\\Default\\date.xml");
        TEST(33,1,L"/query /tn Rejected");
    } else ExitProcess(90);
    ExitProcess(0);
}
