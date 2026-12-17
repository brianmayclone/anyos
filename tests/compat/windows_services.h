// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ coverage for the WXE service database.
#pragma once
#define SC_API __declspec(dllimport) __stdcall
SC_API uintptr_t OpenSCManagerW(const uint16_t *, const uint16_t *, unsigned);
SC_API uintptr_t OpenServiceW(uintptr_t, const uint16_t *, unsigned);
SC_API int CloseServiceHandle(uintptr_t);
SC_API int QueryServiceStatusEx(uintptr_t, unsigned, unsigned *, unsigned, unsigned *);
SC_API int QueryServiceStatus(uintptr_t, unsigned *);
SC_API int QueryServiceConfigW(uintptr_t, void *, unsigned, unsigned *);
#undef SC_API

static int test_services(void) {
    unsigned status[10], needed = 0;
    uintptr_t key;
    if (OpenSCManagerW(L"remote", 0, 1) || GetLastError() != 50 || OpenSCManagerW(0, L"Missing", 1) ||
        GetLastError() != 1065)
        return 171;
    uintptr_t manager = OpenSCManagerW(0, L"servicesactive", 0);
    if (!manager || OpenServiceW(manager, L"WXE.Missing", 4) || GetLastError() != 1060 ||
        OpenServiceW(manager, L"bad\\name", 4) || GetLastError() != 123 ||
        QueryServiceStatus(manager, status) || GetLastError() != 6 || !CloseServiceHandle(manager) ||
        CloseServiceHandle(manager) || GetLastError() != 6 || OpenServiceW(manager, L"stale", 4) ||
        GetLastError() != 6)
        return 172;
    // A nonprivileged process must not be able to write to the machine hive.
    long err = RegCreateKeyExW(0x80000002u, L"SYSTEM\\CurrentControlSet\\Services\\WXE.Probe", 0, 0, 0, 0x103,
                               0, &key, 0);
    if (err == 5)
        return OpenSCManagerW(0, 0, 2) || GetLastError() != 5 ? 173 : 0;
    unsigned type = 16, start = 3, error = 1;
    static const uint16_t path[] = L"C:\\WXE.Probe.exe";
    if (err || RegSetValueExW(key, L"Type", 0, 4, &type, 4) ||
        RegSetValueExW(key, L"Start", 0, 4, &start, 4) ||
        RegSetValueExW(key, L"ErrorControl", 0, 4, &error, 4) ||
        RegSetValueExW(key, L"ImagePath", 0, 2, path, sizeof path) ||
        RegSetValueExW(key, L"DisplayName", 0, 1, L"Test", 10) || RegCloseKey(key))
        return 174;
    manager = OpenSCManagerW(0, 0, 1);
    uintptr_t read = OpenServiceW(manager, L"wXe.PrObE", 0x80000000u);
    uintptr_t config = OpenServiceW(manager, L"WXE.Probe", 1);
    if (!read || !config || !CloseServiceHandle(manager) ||
        QueryServiceStatusEx(config, 0, status, sizeof status, &needed) || GetLastError() != 5 ||
        QueryServiceStatusEx(read, 1, status, sizeof status, &needed) || GetLastError() != 124)
        return 175;
    status[0] = 77;
    status[9] = 78;
    if (QueryServiceStatusEx(read, 0, status, 35, &needed) || GetLastError() != 122 || needed != 36 ||
        status[0] != 77 || !QueryServiceStatusEx(read, 0, status, 36, &needed) || status[0] != type ||
        status[1] != 1 || status[7] || status[8] || status[9] != 78)
        return 176;
    struct {
        unsigned type, start, error;
        uint16_t *path, *group;
        unsigned tag;
        uint16_t *deps, *account, *display;
    } *view;
    union {
        uintptr_t alignment;
        unsigned char bytes[160];
    } buf;
    view = (void *)buf.bytes;
    if (QueryServiceConfigW(config, 0, 0, &needed) || GetLastError() != 122 ||
        needed != sizeof *view + sizeof path + 10 || needed >= sizeof buf)
        return 181;
    buf.bytes[needed] = 61;
    buf.bytes[0] = 72;
    if (QueryServiceConfigW(config, view, needed - 1, &needed) || GetLastError() != 122 ||
        buf.bytes[0] != 72 || !QueryServiceConfigW(config, view, needed, &needed) ||
        buf.bytes[needed] != 61 || view->type != type || view->start != start || view->error != error ||
        view->path != (uint16_t *)(view + 1) || view->display != view->path + sizeof path / 2 ||
        view->path[1] != ':' || view->display[0] != 'T' || view->display[4] || view->tag || view->deps)
        return 182;
    status[7] = 79;
    if (!QueryServiceStatus(read, status) || status[7] != 79 || !CloseServiceHandle(config) ||
        !CloseServiceHandle(read) || QueryServiceStatus(read, status) || GetLastError() != 6)
        return 177;
    return 0;
}
