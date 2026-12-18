// SPDX-License-Identifier: MIT
// Both PE architectures launch a second copy, which must be the one
// created by the service manager. An ordinary process cannot attach.
#pragma once
#define SC_API __declspec(dllimport) __stdcall
SC_API void Sleep(unsigned);
SC_API unsigned GetCurrentProcessId(void);
SC_API unsigned GetCurrentThreadId(void);
#undef SC_API

typedef void (__stdcall *ProbeServiceMain)(unsigned, uint16_t **);
typedef unsigned (__stdcall *ProbeControl)(unsigned, unsigned, void *, void *);
typedef struct { const uint16_t *name; ProbeServiceMain main; } ProbeService;
typedef int (__stdcall *ProbeStart)(uintptr_t, unsigned, const uint16_t **);
typedef int (__stdcall *ProbeSend)(uintptr_t, unsigned, unsigned *);
typedef int (__stdcall *ProbeDispatch)(const ProbeService *);
typedef int (__stdcall *ProbeReport)(uintptr_t, const unsigned *);
typedef uintptr_t (__stdcall *ProbeRegister)(const uint16_t *, ProbeControl, void *);
static const uint16_t process_name[] = L"WXE.Service.Process";
static const uint16_t process_key[] = L"SYSTEM\\CurrentControlSet\\Services\\WXE.Service.Process";
static unsigned probe_status[7] = {16, 4, 1};
static uintptr_t report_handle;
static ProbeReport report;
static unsigned stop_probe;

static unsigned __stdcall probe_control(unsigned code, unsigned event, void *data, void *context) {
    if (GetCurrentThreadId() != GetCurrentProcessId() || event || data || context != probe_status)
        return 87;
    if (code == 4)
        return !report(report_handle, probe_status);
    if (code != 1)
        return 1052;
    probe_status[1] = 3;
    probe_status[2] = 0;
    if (!report(report_handle, probe_status))
        return 13;
    probe_status[1] = 1;
    if (!report(report_handle, probe_status))
        return 13;
    __atomic_store_n(&stop_probe, 1, __ATOMIC_RELEASE);
    return 0;
}
static void __stdcall probe_main(unsigned count, uint16_t **args) {
    if (count != 3 || !args || !args[0] || !args[1] || !args[2] || args[3] ||
        args[1][0] != 0x3a9 || args[1][1] != ' ' || args[1][2] != 'X' || args[1][3] ||
        *args[2] || GetCurrentThreadId() == GetCurrentProcessId())
        return;
    for (unsigned i = 0; i < sizeof process_name / 2; ++i)
        if (args[0][i] != process_name[i])
            return;
    uintptr_t module = GetModuleHandleA("advapi32.dll");
    ProbeRegister reg = GetProcAddress(module, "RegisterServiceCtrlHandlerExW");
    report = GetProcAddress(module, "SetServiceStatus");
    if (!reg || !report)
        return;
    report_handle = reg(args[0], probe_control, probe_status);
    if (!report_handle || report(report_handle + 1, probe_status) || GetLastError() != 6 ||
        !report(report_handle, probe_status))
        return;
    for (unsigned i = 0; i < 1000 && !__atomic_load_n(&stop_probe, __ATOMIC_ACQUIRE); ++i)
        Sleep(10);
}
static const ProbeService table_probe[] = {{process_name, probe_main}, {0, 0}};
int run_service_probe(void) {
    ProbeDispatch run = GetProcAddress(GetModuleHandleA("advapi32.dll"), "StartServiceCtrlDispatcherW");
    return run && run(table_probe) ? 0 : 572;
}

static int test_service_process(uintptr_t sc, CreateServiceProc create) {
    uintptr_t module = GetModuleHandleA("advapi32.dll");
    ProbeStart start = GetProcAddress(module, "StartServiceW");
    ProbeSend control = GetProcAddress(module, "ControlService");
    ProbeDispatch run = GetProcAddress(module, "StartServiceCtrlDispatcherW");
    typedef unsigned (__stdcall *GetName)(uintptr_t, uint16_t *, unsigned);
    GetName get_name = GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetModuleFileNameW");
    if (!run || !start || !control || !get_name || run(table_probe) || GetLastError() != 1063)
        return 573;
    uint16_t line[300];
    line[0] = '"';
    unsigned n = get_name(0, line + 1, 280);
    static const uint16_t suffix[] = L"\" zsvc";
    if (!n || n >= 280)
        return 574;
    for (unsigned i = 0; i < sizeof suffix / 2; ++i)
        line[n + 1 + i] = suffix[i];
    // A process which exits without connecting must not leave the
    // configured name reserved or be mistaken for a running service.
    line[n + 3] = 'q';
    uintptr_t disconnected = create(sc, process_name, NULL, 0x14, 16, 3, 1, line, 0, 0, 0, 0, 0);
    unsigned stopped[7];
    if (!disconnected || start(disconnected, 0, NULL) || GetLastError() != 1067 ||
        !QueryServiceStatus(disconnected, stopped) || stopped[1] != 1 ||
        !CloseServiceHandle(disconnected) || RegDeleteKeyExW(0x80000002u, process_key, 0x100, 0))
        return 580;
    line[n + 3] = 'z';
    uintptr_t h = create(sc, process_name, NULL, 0xf01ff, 16, 3, 1, line, 0, 0, 0, 0, 0);
    uintptr_t limited = OpenServiceW(sc, process_name, 4);
    unsigned status[9], need;
    if (!h || !limited || start(limited, 0, NULL) || GetLastError() != 5 ||
        control(limited, 1, status) || GetLastError() != 5 || !CloseServiceHandle(limited) ||
        control(h, 1, status) || GetLastError() != 1062 || start(h, 1, NULL) || GetLastError() != 87)
        return 575;
    const uint16_t *args[2] = {L"\u03a9 X", L""};
    if (!start(h, 2, args))
        return 576;
    for (unsigned i = 0; i < 500; ++i) {
        if (!QueryServiceStatusEx(h, 0, status, sizeof status, &need))
            return 577;
        if (status[1] != 2)
            break;
        Sleep(10);
    }
    if (status[1] != 4 || status[2] != 1 || !status[7] || status[7] == GetCurrentProcessId() ||
        start(h, 0, NULL) || GetLastError() != 1056)
        return 578;
    if (!control(h, 4, status) || status[1] != 4 || !control(h, 1, status) || status[1] != 1 ||
        !QueryServiceStatusEx(h, 0, status, sizeof status, &need) || status[1] != 1 || status[7] ||
        !CloseServiceHandle(h) || RegDeleteKeyExW(0x80000002u, process_key, 0x100, 0))
        return 579;
    return 0;
}
