// SPDX-License-Identifier: MIT
// A terminal action runs after the transaction status is fixed. Communicate
// its verdict to this process separately so a missing callback fails the test.
#include <stdint.h>
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
#define RESULT L"WXE_COST_PREFIX_RESULT"
API int SetEnvironmentVariableW(const W *, const W *);
API void OutputDebugStringA(const char *);

#ifdef ACTION_DLL
API unsigned MsiGetPropertyW(unsigned, const W *, W *, unsigned *);
API unsigned MsiGetTargetPathW(unsigned, const W *, W *, unsigned *);

static unsigned client;
static const W expected[] = L"C:\\Program Files (x86)\\MsiCostProbe\\";

static int matches(unsigned session, const W *name, const W *want, int target) {
    W value[260];
    unsigned n = 260;
    unsigned status = target ? MsiGetTargetPathW(session, name, value, &n)
                             : MsiGetPropertyW(session, name, value, &n);
    if (status || n >= 260 || value[n]) return 0;
    for (unsigned i = 0; i < n; ++i)
        if (!want[i] || value[i] != want[i]) return 0;
    return !want[n];
}

unsigned __stdcall Begin(unsigned session) {
    if (!session || client || !matches(session, L"ProductName", L"anyOS MSI Cost Probe", 0) ||
        !matches(session, L"ARPINSTALLLOCATION", L"", 0)) {
        OutputDebugStringA("cost32: invalid initial session or properties\n");
        return 1603;
    }
    client = session;
    OutputDebugStringA("cost32: early action passed\n");
    return 0;
}

unsigned __stdcall Finish(unsigned session) {
    if (!client || session != client ||
        !matches(session, L"ProductName", L"anyOS MSI Cost Probe", 0)) {
        OutputDebugStringA("cost32: terminal session or product mismatch\n");
        return 1603;
    }
    client = 0;
    if (!matches(session, L"CostingComplete", L"1", 0) ||
        !matches(session, L"INSTALLDIR", expected, 1) ||
        !matches(session, L"INSTALLDIR", expected, 0)) {
        OutputDebugStringA("cost32: INSTALLDIR costing failed\n");
        return 1603;
    }
    if (!matches(session, L"ARPINSTALLLOCATION", expected, 0)) {
        OutputDebugStringA("cost32: ARPINSTALLLOCATION mismatch\n");
        return 1603;
    }
    OutputDebugStringA("cost32: anyOS MSI Cost Probe ARPINSTALLLOCATION=C:\\Program Files (x86)\\MsiCostProbe\\\n");
    return SetEnvironmentVariableW(RESULT, L"1") ? 0 : 1603;
}
#else
API unsigned MsiInstallProductW(const W *, const W *);
API unsigned GetEnvironmentVariableW(const W *, W *, unsigned);
API __declspec(noreturn) void ExitProcess(unsigned);
void mainCRTStartup(void) {
    if (!SetEnvironmentVariableW(RESULT, L"0")) ExitProcess(10);
    unsigned status = MsiInstallProductW(L"C:\\game\\cost32.msi", L"");
    if (status) ExitProcess(status);
    W result[2];
    if (GetEnvironmentVariableW(RESULT, result, 2) != 1 || result[0] != '1' || result[1])
        ExitProcess(11);
    OutputDebugStringA("cost32: terminal action passed\n");
    ExitProcess(0);
}
#endif
