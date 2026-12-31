// SPDX-License-Identifier: MIT
// The Condition table of C:\level.msi changes the level of features: one comes,
// one goes. The needed space tells which components take part. Exit code 0, or
// the failed line.
typedef unsigned U;
typedef unsigned short W;
#define API(t) __declspec(dllimport) t __stdcall
API(U) MsiOpenPackageW(const W *, U *);
API(U) MsiDoActionW(U, const W *);
API(U) MsiGetPropertyW(U, const W *, W *, U *);
API(U) MsiSetPropertyW(U, const W *, const W *);
API(U) MsiSetInternalUI(U, void *);
API(U) MsiCloseHandle(U);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static U session;

// The space in units of 512 bytes, a single digit here
static U space(const W *wanted) {
    W text[8];
    U n = 8;
    CHECK(!MsiSetPropertyW(session, L"WANTED", wanted));
    CHECK(!MsiDoActionW(session, L"CostFinalize"));
    CHECK(!MsiGetPropertyW(session, L"PrimaryVolumeSpaceRequired", text, &n) && n == 1);
    return text[0] - '0';
}

void mainCRTStartup(void) {
    MsiSetInternalUI(2, 0);
    CHECK(!MsiOpenPackageW(L"C:\\level.msi", &session));
    CHECK(!MsiDoActionW(session, L"CostInitialize") && !MsiDoActionW(session, L"FileCost"));
    CHECK(space(0) == 1 + 4);    // Main and Leaves
    CHECK(space(L"1") == 1 + 2); // Main and Comes
    CHECK(space(L"2") == 1 + 4); // Comes has a level above INSTALLLEVEL
    CHECK(space(L"1") == 1 + 2 && space(0) == 1 + 4);
    // Two rows that hold and disagree have no defined result.
    CHECK(!MsiSetPropertyW(session, L"WANTED", L"3") && MsiDoActionW(session, L"CostFinalize"));
    // Also if one of them has the level from the Feature table, in any order.
    CHECK(!MsiSetPropertyW(session, L"WANTED", L"4") && MsiDoActionW(session, L"CostFinalize"));
    CHECK(!MsiSetPropertyW(session, L"WANTED", L"5") && MsiDoActionW(session, L"CostFinalize"));
    CHECK(space(0) == 1 + 4);
    CHECK(!MsiCloseHandle(session));
    ExitProcess(0);
}
