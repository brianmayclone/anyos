// SPDX-License-Identifier: MIT
// A custom action runs other actions of its session, as the setup of Citrix
// Workspace does to count the costs again. Exit code 0, or the failed line.
typedef unsigned U;
typedef unsigned short W;
typedef __UINTPTR_TYPE__ P;
#define API(t) __declspec(dllimport) t __stdcall
API(U) MsiDoActionW(U, const W *);
API(U) MsiSetPropertyW(U, const W *, const W *);
API(U) MsiGetPropertyW(U, const W *, W *, U *);
API(P) CreateThread(void *, P, U(__stdcall *)(void *), void *, U, void *);
API(U) WaitForSingleObject(P, U);
API(int) GetExitCodeThread(P, U *);
API(int) CloseHandle(P);

static int is(U session, const W *name, W wanted) {
    W value[8];
    U n = 8;
    return !MsiGetPropertyW(session, name, value, &n) && (wanted ? n == 1 && value[0] == wanted : !n);
}
#ifdef DLL
static U __stdcall other(void *session) {
    return MsiDoActionW((U)(P)session, L"FileCost");
}
#define CHECK(x) do { if (!(x)) return MsiSetPropertyW(session, L"Line", L"" LINE(__LINE__)) + 1603; } while (0)
#define LINE(n) TEXT(n)
#define TEXT(n) L## #n
__declspec(dllexport) U __stdcall Inner(U session) {
    return is(session, L"Stage", '1') ? MsiSetPropertyW(session, L"Stage", L"2") : 1603;
}
__declspec(dllexport) U __stdcall Outer(U session) {
    CHECK(!MsiDoActionW(session, L"CostInitialize") && !MsiDoActionW(session, L"FileCost"));
    CHECK(!MsiDoActionW(session, L"CostFinalize") && is(session, L"CostingComplete", '1'));
    CHECK(!MsiDoActionW(session, L"SetStage") && is(session, L"Stage", '1'));
    CHECK(!MsiDoActionW(session, L"Inner") && is(session, L"Stage", '2'));
    CHECK(MsiDoActionW(session, L"Inner") == 1603 && MsiDoActionW(session, L"Missing") == 50);
    // The session still belongs to this action and to its thread.
    U code = 0;
    P thread = CreateThread(0, 0, other, (void *)(P)session, 0, 0);
    CHECK(thread && !WaitForSingleObject(thread, 30000) && GetExitCodeThread(thread, &code) && code == 170);
    CloseHandle(thread);
    CHECK(!MsiDoActionW(session, L"FileCost"));
    return MsiSetPropertyW(session, L"Stage", L"3");
}
int __stdcall _DllMainCRTStartup(void *module, U reason, void *reserved) {
    (void)module, (void)reason, (void)reserved;
    return 1;
}
#else
API(U) MsiOpenPackageW(const W *, U *);
API(U) MsiCloseHandle(U);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
void mainCRTStartup(void) {
    U session = 0;
    CHECK(!MsiOpenPackageW(L"C:\\Users\\Public\\nested.msi", &session));
    U status = MsiDoActionW(session, L"Outer");
    if (status) {
        W line[8];
        U n = 8, value = 0;
        if (!MsiGetPropertyW(session, L"Line", line, &n))
            for (U i = 0; i < n; ++i) value = value * 10 + line[i] - '0';
        ExitProcess(value ? value : status);
    }
    CHECK(is(session, L"Stage", '3') && !MsiDoActionW(session, L"CostFinalize") && !MsiCloseHandle(session));
    ExitProcess(0);
}
#endif
