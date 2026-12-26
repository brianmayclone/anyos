// SPDX-License-Identifier: MIT
// Part of windows_setup_service.c. Shared memory outlives the program that made
// it while another one uses it, a program that asks for memory meanwhile gets
// none of its pages, and the last user gives all of them back.
#define ORPHAN L"Global\\WXE.Setup.Orphan"
#define ORPHAN_MADE L"Global\\WXE.Setup.OrphanMade"
#define STRANGER_MADE L"Global\\WXE.Setup.StrangerMade"
#define STRANGER_ENDS L"Global\\WXE.Setup.StrangerEnds"
enum { ORPHAN_BYTES = 64 << 20, OLD = 0x23520000, NEW = 0x52320000, OTHER = 0x11110000 };
__declspec(dllimport) void *__stdcall VirtualAlloc(void *, uintptr_t, U, U);
int API UnmapViewOfFile(const void *);
int API GlobalMemoryStatusEx(void *);

static void fill(U *at, U bytes, U with) {
    for (U i = 0; i < bytes / 4; ++i) at[i] = with ^ i;
}
static int holds_only(const U *at, U bytes, U with) {
    for (U i = 0; i < bytes / 4; ++i)
        if (at[i] != (with ^ i)) return 0;
    return 1;
}
// The program that makes the memory. It is ended from outside.
static void makes_orphan(void) {
    struct { U size; void *list; int inherit; } attributes = {3 * sizeof(H), 0, 0};
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;GA;;;BA)", 1, &attributes.list, 0)) ExitProcess(2);
    H made = CreateFileMappingW((H)NONE, &attributes, 4, 0, ORPHAN_BYTES, ORPHAN);
    U *view = made ? MapViewOfFile(made, 6, 0, 0, 0) : 0;
    if (!view) ExitProcess(3);
    fill(view, ORPHAN_BYTES, OLD);
    CreateEventW(0, 1, 1, ORPHAN_MADE);
    Sleep(120000);
    ExitProcess(4);
}
// A program that has nothing to do with it and asks for twice as much
static void is_stranger(void) {
    U *own = VirtualAlloc(0, 2 * ORPHAN_BYTES, 0x3000, 4);
    if (!own) ExitProcess(2);
    for (U i = 0; i < 2 * ORPHAN_BYTES / 4; ++i)
        if (own[i]) ExitProcess(3);
    fill(own, 2 * ORPHAN_BYTES, OTHER);
    H ends = CreateEventW(0, 1, 0, STRANGER_ENDS);
    CreateEventW(0, 1, 1, STRANGER_MADE);
    WaitForSingleObject(ends, 120000);
    ExitProcess(holds_only(own, 2 * ORPHAN_BYTES, OTHER) ? 1 : 4);
}
// The service: 0 opens the memory, 1 uses it when its maker is gone, 2 lets go.
static U uses_orphan(U step) {
    static H orphan;
    static U *view;
    if (step == 0)
        return (orphan = OpenFileMappingW(6, 0, ORPHAN)) && (view = MapViewOfFile(orphan, 6, 0, 0, 0)) && holds_only(view, ORPHAN_BYTES, OLD);
    if (step == 1) {
        if (!view || !holds_only(view, ORPHAN_BYTES, OLD)) return 0;
        fill(view, ORPHAN_BYTES, NEW);
        return holds_only(view, ORPHAN_BYTES, NEW);
    }
    return holds_only(view, ORPHAN_BYTES, NEW) && UnmapViewOfFile(view) && CloseHandle(orphan);
}
static int appears(const W *event) {
    for (U i = 0; i < 3000; ++i, Sleep(10)) {
        H found = OpenEventW(SYNCHRONIZE, 0, event);
        if (found) return CloseHandle(found);
    }
    return 0;
}
static U free_megabytes(void) {
    uint64_t status[8] = {64};
    return GlobalMemoryStatusEx(status) ? (U)(status[2] >> 20) : 0;
}
