// SPDX-License-Identifier: MIT
// Run from C:\game with the optional D3D11 and DXGI pair beside this probe.
// Both imports are resolved at PE startup. Do not initialize a GPU here.
#include <windows.h>
#ifdef TEST_PROVIDER_CHILD
__declspec(dllimport) HRESULT CreateDXGIFactory1(const GUID *, void **);
__declspec(dllimport) HRESULT D3D11CreateDevice(void *, unsigned, HMODULE, unsigned,
    const unsigned *, unsigned, unsigned, void **, unsigned *, void **);
static void *volatile imports[] = {(void *)CreateDXGIFactory1, (void *)D3D11CreateDevice};

static int selected(const char *name, const char *app, const char *native, int local) {
    HMODULE current = GetModuleHandleA(name);
    if (!current || GetModuleHandleA(local ? app : native) != current) return 0;
    HMODULE system = LoadLibraryA(native);
    return system && GetModuleHandleA(native) == system &&
        (system != current) == local && GetModuleHandleA(name) == current;
}
void mainCRTStartup(void) {
    char value[32];
    int local = GetEnvironmentVariableA("WXE_D3D11_PROVIDER", value, sizeof value) > 0;
    if (!imports[0] || !imports[1]) ExitProcess(3);
    if (!selected("dxgi.dll", "C:\\game\\dxgi.dll", "C:\\Windows\\System32\\dxgi.dll", local))
        ExitProcess(4);
    if (!selected("d3d11.dll", "C:\\game\\d3d11.dll", "C:\\Windows\\System32\\d3d11.dll", local))
        ExitProcess(5);
    ExitProcess(0);
}
#else
static DWORD test_child(int local) {
    static const wchar_t system_env[] = L"SystemRoot=C:\\Windows\0";
    static const wchar_t local_env[] = L"SystemRoot=C:\\Windows\0WXE_D3D11_PROVIDER=application\0";
    wchar_t cmd[] = L"C:\\game\\provider-child.exe";
    STARTUPINFOW start = {.cb = sizeof(start)};
    PROCESS_INFORMATION process;
    if (!CreateProcessW(NULL, cmd, NULL, NULL, FALSE, CREATE_UNICODE_ENVIRONMENT,
            (void *)(local ? local_env : system_env), L"C:\\Windows", &start, &process))
        return 1;
    DWORD result = 2;
    if (!WaitForSingleObject(process.hProcess, 10000))
        GetExitCodeProcess(process.hProcess, &result);
    CloseHandle(process.hThread);
    CloseHandle(process.hProcess);
    return result;
}
void mainCRTStartup(void) {
    DWORD result = test_child(0);
    if (result) ExitProcess(result);
    result = test_child(1);
    ExitProcess(result ? 10 + result : 0);
}
#endif
