// SPDX-License-Identifier: MIT
#pragma once
API U RmStartSession(U *, U, W *);
API U RmRegisterResources(U, U, const W *const *, U, const void *, U, const W *const *);
API U RmGetList(U, U *, U *, void *, U *);
API U RmEndSession(U);
API U GetCurrentProcessId(void);
API Handle CreateFileW(const W *, U, U, const void *, U, U, Handle);
API int CloseHandle(Handle);

static int test_restart_manager(void) {
    U id, needed = 0, count = 0, reboot;
    W key[33];
    if (RmStartSession(&id, 1, key) != 160 || RmStartSession(&id, 0, key) || !id || !key[0] || key[32])
        return 213;
    const W *paths[] = {L"C:/Users/Default/odt/checkcrypt.exe", L"C:/Users/Default/odt/checkcrypt.exe"};
    const W *relative = L"path";
    if (RmRegisterResources(id, 1, &relative, 0, NULL, 0, NULL) != 160 ||
        RmRegisterResources(id, 2, paths, 0, NULL, 0, NULL) ||
        RmGetList(id, &needed, &count, NULL, &reboot) || needed || count || reboot)
        return 214;
    Handle file = CreateFileW(paths[0], 0x80000000, 7, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX || RmGetList(id, &needed, &count, NULL, &reboot) != 234 ||
        needed != 1 || count || reboot)
        return 215;
    struct {
        U pid, start_low, start_high;
        W name[256], service[64];
        U type, status, session, restartable;
    } info;
    count = 1;
    if (RmGetList(id, &needed, &count, &info, &reboot) || needed != 1 || count != 1 || reboot ||
        info.pid != GetCurrentProcessId() || !info.start_high || !info.name[0] ||
        info.status != 1 || info.restartable || !CloseHandle(file))
        return 216;
    count = 0;
    if (RmGetList(id, &needed, &count, NULL, &reboot) || needed || count || reboot ||
        RmEndSession(id) || RmEndSession(id) != 6 || RmGetList(id, &needed, &count, NULL, &reboot) != 6)
        return 217;
    return 0;
}
