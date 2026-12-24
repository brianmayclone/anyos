// SPDX-License-Identifier: MIT
// A process handle is shared by the creating process's threads only.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API H CreateThread(void *, H, U (__stdcall *)(void *), void *, U, U *);
API U GetModuleFileNameW(H, W *, U);
API const W *GetCommandLineW(void);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int CloseHandle(H);
API H CreateEventW(void *, int, int, const W *);
API H OpenEventW(U, int, const W *);
API int SetEvent(H);
API U GetLastError(void);
API int GetExitCodeProcess(H, U *);
API __declspec(noreturn) void ExitProcess(U);

#ifdef _WIN64
API H CreateFileMappingW(H, void *, U, U, U, const W *);
API H OpenFileMappingW(U, int, const W *);
API volatile H *MapViewOfFile(H, U, U, U, size_t);
API int UnmapViewOfFile(const volatile void *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int ReadFile(H, void *, U, U *, void *);
API int WriteFile(H, const void *, U, U *, void *);
API int DeleteFileW(const W *);
API H CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);
API H CreateIoCompletionPort(H, H, H, U);
static const W link[] = L"\\\\.\\pipe\\WxeChildPair";
static const W scratch[] = L"wxe-child-transfer.tmp";
static const W journal[] = L"wxe-child-journal.tmp";
API int DuplicateHandle(H, H, H, H *, U, int, U);
static const W exchange[] = L"Local\\WXEChildHandleExchange";
static const W ready[] = L"Local\\WXEChildSectionReady";
static const W ack[] = L"Local\\WXEChildSectionTaken";
static void check_received(void) {
    H channel = OpenFileMappingW(6, 0, exchange);
    volatile H *box = MapViewOfFile(channel, 2, 0, 0, 0);
    if (!box || !CloseHandle(channel)) ExitProcess(10);
    H h = *box;
    H file = box[1];
    H mapped_file = CreateFileMappingW(file, NULL, 2, 0, 0, NULL);
    if (!mapped_file) ExitProcess(38);
    box[8] = mapped_file;
    char byte;
    U size;
    if (!CloseHandle(box[2]) || !ReadFile(file, &byte, 1, &size, NULL) || size != 1 || byte != 'Z' ||
        CreateFileMappingW(file, NULL, 4, 0, 0, NULL) || !CloseHandle(file)) ExitProcess(17);
    if (!WriteFile(box[3], "child", 5, &size, NULL) || size != 5 || !CloseHandle(box[3]))
        ExitProcess(21);
    // A copy has the rights of the handle it was made from.
    if (!WriteFile(box[9], "log", 3, &size, NULL) || size != 3 ||
        ReadFile(box[9], &byte, 1, &size, NULL) || GetLastError() != 5 || !CloseHandle(box[9])) ExitProcess(40);
    if (!WriteFile(box[10], "end", 3, &size, NULL) || size != 3 ||
        ReadFile(box[10], &byte, 1, &size, NULL) || GetLastError() != 5 || !CloseHandle(box[10])) ExitProcess(41);
    if (WriteFile(box[11], "x", 1, &size, NULL) || GetLastError() != 5 ||
        !ReadFile(box[11], &byte, 1, &size, NULL) || !CloseHandle(box[11])) ExitProcess(42);
    H server = box[4], client = box[5];
    if (!ReadFile(client, &byte, 1, &size, NULL) || size != 1 || byte != 'Q' ||
        !WriteFile(client, "R", 1, &size, NULL) || size != 1 ||
        !ReadFile(server, &byte, 1, &size, NULL) || size != 1 || byte != 'R' ||
        !CloseHandle(client) || !CloseHandle(server)) ExitProcess(27);
    H notify = OpenEventW(2, 0, ready), done = OpenEventW(0x100000, 0, ack);
    H mem = CreateFileMappingW(UINTPTR_MAX, NULL, 4, 0, 4096, NULL);
    volatile H *reply = MapViewOfFile(mem, 2, 0, 0, 0);
    H offer;
    if (!notify || !done || !reply) ExitProcess(31);
    *reply = 0x87654321;
    if (!UnmapViewOfFile(reply) || !DuplicateHandle(UINTPTR_MAX, mem, UINTPTR_MAX, &offer, 4, 0, 0)
        || !CloseHandle(mem)) ExitProcess(32);
    box[6] = offer;
    box[7] = done;
    if (!SetEvent(notify) || WaitForSingleObject(done, 10000) || CloseHandle(offer) ||
        !CloseHandle(mapped_file) || !CloseHandle(notify) || !CloseHandle(done)) ExitProcess(33);
    if (!UnmapViewOfFile(box) || !h || MapViewOfFile(h, 2, 0, 0, 0) || GetLastError() != 5)
        ExitProcess(11);
    volatile H *data = MapViewOfFile(h, 4, 0, 0, 0);
    if (!data || !CloseHandle(h) || *data != 0x1234abcd || !UnmapViewOfFile(data)) ExitProcess(12);
}
// Copy a handle into the child and close the copy from here. Files move
// in one direction only, and a pipe bound to a completion port stays.
static int passes(H child, H object, int inherit) {
    H target = 0;
    return DuplicateHandle(UINTPTR_MAX, object, child, &target, 0, inherit, 2) && target &&
           DuplicateHandle(child, target, 0, NULL, 0, 0, 1) &&
           !DuplicateHandle(child, target, 0, NULL, 0, 0, 1) && GetLastError() == 6;
}
static H send_readonly(H child, H event, const W *file_path) {
    H channel = CreateFileMappingW(UINTPTR_MAX, NULL, 4, 0, 4096, exchange);
    H full = CreateFileMappingW(UINTPTR_MAX, NULL, 4, 0, 4096, NULL);
    volatile H *box = MapViewOfFile(channel, 2, 0, 0, 0);
    volatile H *data = MapViewOfFile(full, 2, 0, 0, 0);
    if (!box || !data) ExitProcess(13);
    *data = 0x1234abcd;
    H reduced, target;
    if (!UnmapViewOfFile(data) || !DuplicateHandle(UINTPTR_MAX, full, UINTPTR_MAX, &reduced, 4, 0, 0) ||
        !CloseHandle(full) || !passes(child, event, 0) ||
        DuplicateHandle(child, reduced, UINTPTR_MAX, &target, 0, 0, 2) ||
        DuplicateHandle(UINTPTR_MAX, reduced, child, &target, 2, 0, 0) ||
        !DuplicateHandle(UINTPTR_MAX, reduced, child, &target, 0, 0, 3) || CloseHandle(reduced))
        ExitProcess(14);
    // A bit that events do not know is left out of the copy's rights. The
    // Chromium sandbox copies a mutex with EVENT_MODIFY_STATE this way.
    H partial = 0;
    if (!DuplicateHandle(UINTPTR_MAX, event, child, &partial, 0x100010, 0, 0) ||
        !DuplicateHandle(child, partial, UINTPTR_MAX, &partial, 0, 0, 3) || SetEvent(partial) || GetLastError() != 5 ||
        !CloseHandle(partial) || !DuplicateHandle(UINTPTR_MAX, event, UINTPTR_MAX, &partial, 0x100010, 0, 0) ||
        SetEvent(partial) || !CloseHandle(partial))
        ExitProcess(39);
    *box = target;
    H file = CreateFileW(file_path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX || !DuplicateHandle(UINTPTR_MAX, file, child, &target, 0, 0, 2))
        ExitProcess(19);
    box[1] = target;
    char byte;
    U size;
    if (!ReadFile(file, &byte, 1, &size, NULL) || size != 1 || byte != 'M' ||
        DuplicateHandle(UINTPTR_MAX, file, child, &target, 0, 1, 2) ||
        DuplicateHandle(UINTPTR_MAX, file, child, &target, 2, 0, 0) ||
        !DuplicateHandle(UINTPTR_MAX, file, child, &target, 0, 0, 3) || CloseHandle(file))
        ExitProcess(18);
    box[2] = target;
    if (CreateFileW(file_path, 0x80000000u, 0, NULL, 3, 0, 0) != UINTPTR_MAX ||
        GetLastError() != 32) ExitProcess(20);
    file = CreateFileW(scratch, 0x40000000u, 3, NULL, 1, 0, 0);
    if (file == UINTPTR_MAX || !CloseHandle(file)) ExitProcess(25);
    // For writing only, for appending only, and with fewer rights
    file = CreateFileW(journal, 0x40000000u, 3, NULL, 2, 0, 0);
    if (file == UINTPTR_MAX || ReadFile(file, &byte, 1, &size, NULL) || GetLastError() != 5 ||
        !WriteFile(file, "my ", 3, &size, NULL) || size != 3 ||
        DuplicateHandle(UINTPTR_MAX, file, child, &target, 0x80000000u, 0, 0) || GetLastError() != 5 ||
        !DuplicateHandle(UINTPTR_MAX, file, child, &target, 0, 0, 2) || !CloseHandle(file)) ExitProcess(45);
    box[9] = target;
    file = CreateFileW(journal, 4, 3, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX || !DuplicateHandle(UINTPTR_MAX, file, child, &target, 0, 0, 3) || CloseHandle(file))
        ExitProcess(46);
    box[10] = target;
    file = CreateFileW(journal, 0xc0000000u, 3, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX || !DuplicateHandle(UINTPTR_MAX, file, child, &target, 0x80000000u, 0, 0) ||
        !CloseHandle(file)) ExitProcess(47);
    box[11] = target;
    file = CreateFileW(scratch, 0xc0000000u, 3, NULL, 3, 0x40000000u, 0);
    if (file == UINTPTR_MAX || DuplicateHandle(UINTPTR_MAX, file, child, &target, 0, 0, 2) ||
        !CloseHandle(file)) ExitProcess(26);
    file = CreateFileW(scratch, 0xc0000000u, 3, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX || !DuplicateHandle(UINTPTR_MAX, file, child, &target, 0, 0, 3) ||
        CloseHandle(file)) ExitProcess(22);
    box[3] = target;
    H server = CreateNamedPipeW(link, 0x40080003, 8, 1, 4096, 4096, 0, NULL);
    H client = CreateFileW(link, 0xc0000000u, 0, NULL, 3, 0x40000000u, 0);
    if (server == UINTPTR_MAX || client == UINTPTR_MAX ||
        !WriteFile(server, "Q", 1, &size, NULL) || size != 1 ||
        !DuplicateHandle(UINTPTR_MAX, server, child, &target, 0, 0, 3) || CloseHandle(server))
        ExitProcess(28);
    box[4] = target;
    if (!DuplicateHandle(UINTPTR_MAX, client, child, &target, 0, 0, 3) || CloseHandle(client))
        ExitProcess(29);
    box[5] = target;
    H bound = CreateNamedPipeW(L"\\\\.\\pipe\\WxeChildBound", 0x40080003, 8, 1, 4096, 4096, 0, NULL);
    H port = CreateIoCompletionPort(bound, 0, 1, 0);
    if (!port || DuplicateHandle(UINTPTR_MAX, bound, child, &target, 0, 0, 2) ||
        !CloseHandle(bound) || !CloseHandle(port)) ExitProcess(30);
    if (!UnmapViewOfFile(box)) ExitProcess(15);
    return channel;
}
#endif

static W path[260];
static const W name[] = L"Local\\WxeWorkerChildBarrier";
static H process[4];
static U status;
static int spawn(W *line, H *info) {
    static H startup[17] = {0};
    startup[0] = sizeof(H) == 4 ? 68 : 104;
    return CreateProcessW(path, line, NULL, NULL, 0, 0, NULL, NULL, startup, info);
}
static U __stdcall start_child(void *arg) {
    (void)arg;
    W line[] = L"probe.exe #wait";
    return spawn(line, process) ? 0 : 1;
}
static U __stdcall wait_child(void *arg) {
    (void)arg;
    if (WaitForSingleObject(process[0], 5000) || !GetExitCodeProcess(process[0], &status))
        status = 0;
    return 0;
}
static void worker(U (__stdcall *fn)(void *)) {
    U id;
    H th = CreateThread(NULL, 0, fn, NULL, 0, &id);
    if (!th || WaitForSingleObject(th, 10000) || !CloseHandle(th)) ExitProcess(1);
}
void mainCRTStartup(void) {
    for (const W *p = GetCommandLineW(); *p; ++p) {
        if (*p != ' ' || p[1] != '#') continue;
        if (p[2] == 'w') {
            H ev = OpenEventW(0x100000, 0, name);
            if (!ev || WaitForSingleObject(ev, 10000) || !CloseHandle(ev)) ExitProcess(2);
#ifdef _WIN64
            check_received();
#endif
            ExitProcess(43);
        }
        // No process handles were inherited from the parent.
        H foreign = 0;
        for (const W *q = p + 2; *q; ++q) foreign = (foreign << 4) | (*q - 'A');
        if (GetExitCodeProcess(foreign, &status) || GetLastError() != 6) ExitProcess(3);
        ExitProcess(44);
    }
    H ev = CreateEventW(NULL, 1, 0, name);
    if (!ev || !GetModuleFileNameW(0, path, 260)) ExitProcess(4);
    worker(start_child);
    if (!process[0] || !GetExitCodeProcess(process[0], &status) || status != 259)
        ExitProcess(5);
    W line[] = L"probe.exe #AAAAAAAAAAAAAAAA";
    for (unsigned i = 0; i < sizeof(H) * 2; ++i)
        line[26-i] += (process[0] >> (4*i)) & 15;
    H sibling[4];
    if (!spawn(line, sibling) || WaitForSingleObject(sibling[0], 5000) ||
        !GetExitCodeProcess(sibling[0], &status) || status != 44 ||
        !CloseHandle(sibling[0]) || !CloseHandle(sibling[1])) ExitProcess(6);
#ifdef _WIN64
    H channel = send_readonly(process[0], ev, path);
    H notify = CreateEventW(NULL, 1, 0, ready), done = CreateEventW(NULL, 1, 0, ack);
#endif
    if (!SetEvent(ev)) ExitProcess(7);
#ifdef _WIN64
    if (!notify || !done || WaitForSingleObject(notify, 5000)) ExitProcess(34);
    volatile H *box = MapViewOfFile(channel, 4, 0, 0, 0);
    H received;
    if (!box) ExitProcess(35);
    for (unsigned i = 6; i <= 7; ++i)
        if (!DuplicateHandle(process[0], box[i], UINTPTR_MAX, &received, 0, i & 1, 2) || !CloseHandle(received))
            ExitProcess(39);
    if (DuplicateHandle(process[0], box[6], UINTPTR_MAX, &received, 2, 0, 0) ||
        !DuplicateHandle(process[0], box[6], UINTPTR_MAX, &received, 0, 0, 3)) ExitProcess(35);
    if (!UnmapViewOfFile(box) || MapViewOfFile(received, 2, 0, 0, 0) || GetLastError() != 5)
        ExitProcess(36);
    volatile H *reply = MapViewOfFile(received, 4, 0, 0, 0);
    if (!reply || *reply != 0x87654321 || !CloseHandle(received) || !UnmapViewOfFile(reply)
        || !SetEvent(done) || !CloseHandle(done) || !CloseHandle(notify)) ExitProcess(37);
#endif
    worker(wait_child);
#ifdef _WIN64
    if (!CloseHandle(channel)) ExitProcess(16);
    H result = CreateFileW(scratch, 0x80000000u, 1, NULL, 3, 0, 0);
    U count;
    char data[5];
    if (result == UINTPTR_MAX || !ReadFile(result, data, sizeof data, &count, NULL) ||
        count != sizeof data || !CloseHandle(result) || !DeleteFileW(scratch)) ExitProcess(23);
    for (U i = 0; i < count; ++i) if (data[i] != "child"[i]) ExitProcess(24);
    char text[10];
    result = CreateFileW(journal, 0x80000000u, 1, NULL, 3, 0, 0);
    if (result == UINTPTR_MAX || !ReadFile(result, text, sizeof text, &count, NULL) ||
        count != 9 || !CloseHandle(result) || !DeleteFileW(journal)) ExitProcess(48);
    for (U i = 0; i < count; ++i) if (text[i] != "my logend"[i]) ExitProcess(49);
#endif
    if (status != 43 || !GetExitCodeProcess(process[0], &status) || status != 43 ||
        !CloseHandle(process[0]) || !CloseHandle(process[1]) || !CloseHandle(ev)) ExitProcess(8);
    ExitProcess(0);
}
