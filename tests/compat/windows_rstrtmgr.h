// SPDX-License-Identifier: MIT
#pragma once
API U RmStartSession(U *, U, W *);
API U RmRegisterResources(U, U, const W *const *, U, const void *, U, const W *const *);
API U RmGetList(U, U *, U *, void *, U *);
API U RmEndSession(U);
API U RmShutdown(U, U, const void *);
API U RmRestart(U, U, const void *);
API U GetCurrentProcessId(void);
API Handle CreateFileW(const W *, U, U, const void *, U, U, Handle);
API int CloseHandle(Handle);

API U RmAddFilter(U, const W *, const U *, const W *, U);
API U RmRemoveFilter(U, const W *, const U *, const W *);
API U RmGetFilterList(U, void *, U, U *);
API U RmCancelCurrentTask(U);

static int test_restart_filters(U id) {
    static const U process[] = {77, 5, 6};
    static union {
        struct { U action, trigger, next; union { const W *name; U process[3]; }; } entry[2];
        U words[64];
    } list;
    U size = 0;
    if (RmAddFilter(id, L"C:/a.exe", NULL, NULL, 3) != 160 || RmAddFilter(id, NULL, NULL, NULL, 1) != 160 ||
        RmAddFilter(id, L"C:/a.exe", process, NULL, 1) != 160 || RmAddFilter(id, L"C:/a.exe", NULL, NULL, 1) ||
        RmAddFilter(id, L"c:\\A.exe", NULL, NULL, 2) || RmAddFilter(id, NULL, process, NULL, 1))
        return 0;
    if (RmGetFilterList(id, NULL, 0, &size) != 234 || size != 2 * sizeof *list.entry + 18 ||
        RmGetFilterList(id, &list, sizeof list, &size) || list.entry[0].action != 2 ||
        list.entry[0].trigger != 1 || list.entry[0].next != sizeof *list.entry ||
        list.entry[0].name[3] != 'A' || list.entry[0].name[8] || list.entry[1].trigger != 2 ||
        list.entry[1].next || list.entry[1].process[2] != 6)
        return 0;
    return !RmRemoveFilter(id, L"C:/a.exe", NULL, NULL) && RmRemoveFilter(id, L"C:/a.exe", NULL, NULL) == 2 &&
           !RmRemoveFilter(id, NULL, process, NULL) && !RmGetFilterList(id, NULL, 0, &size) && !size &&
           !RmCancelCurrentTask(id) && RmCancelCurrentTask(0) == 6;
}

static int test_restart_manager(void) {
    U id, needed = 0, count = 0, reboot;
    W key[33];
    if (RmStartSession(&id, 1, key) != 160 || RmStartSession(&id, 0, key) || !id || !key[0] || key[32])
        return 213;
    if (!test_restart_filters(id))
        return 218;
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
        info.status != 1 || info.restartable || RmShutdown(id, 2, NULL) != 160 ||
        RmShutdown(id, 0, NULL) != 351 || !CloseHandle(file))
        return 216;
    count = 0;
    if (RmGetList(id, &needed, &count, NULL, &reboot) || needed || count || reboot ||
        RmShutdown(id, 1, NULL) || RmRestart(id, 1, NULL) != 160 || RmRestart(id, 0, NULL) ||
        RmEndSession(id) || RmShutdown(id, 0, NULL) != 6 || RmEndSession(id) != 6 || RmGetList(id, &needed, &count, NULL, &reboot) != 6)
        return 217;
    return 0;
}
