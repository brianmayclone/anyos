// Exercise application-posted packets and timer waits in the Win64 guest.
// The key and overlapped fields are opaque and must survive at full width.
IMPORT uint64_t GetTickCount64(void);
IMPORT uintptr_t CreateIoCompletionPort(uintptr_t, uintptr_t, uintptr_t, unsigned);
IMPORT int PostQueuedCompletionStatus(uintptr_t, unsigned, uintptr_t, uintptr_t);
IMPORT int GetQueuedCompletionStatus(uintptr_t, unsigned *, uintptr_t *, uintptr_t *, unsigned);
IMPORT uintptr_t CreateWaitableTimerA(const void *, int, const char *);
IMPORT uintptr_t CreateWaitableTimerW(const void *, int, const Unit *);
IMPORT int SetWaitableTimer(uintptr_t, const int64_t *, int, void *, void *, int);
IMPORT int SetWaitableTimerEx(uintptr_t, const int64_t *, int, void *, void *, void *, unsigned);
IMPORT int CancelWaitableTimer(uintptr_t);
IMPORT unsigned WaitForSingleObjectEx(uintptr_t, unsigned, int);
IMPORT void InitializeSListHead(void *);
IMPORT uint16_t QueryDepthSList(void *);
IMPORT void *InterlockedPushEntrySList(void *, void *);
IMPORT void *InterlockedPopEntrySList(void *);
IMPORT void *InterlockedFlushSList(void *);

static const uintptr_t test_key = 0x1234567887654321, test_overlapped = 0x112345678;
static unsigned dispatch_worker(void *arg) {
    uintptr_t *objects = arg;
    if (WaitForSingleObjectEx(objects[1], 5000, 0) || WaitForSingleObject(objects[1], 0) != 258)
        return 1;
    return !PostQueuedCompletionStatus(objects[0], 91, test_key, test_overlapped);
}

static void test_dispatch(void) {
    _Alignas(16) uintptr_t head[2], a[2], b[2];
    InitializeSListHead(head);
    if (InterlockedPushEntrySList(head, a) || InterlockedPushEntrySList(head, b) != a ||
        b[0] != (uintptr_t)a || QueryDepthSList(head) != 2 || InterlockedPopEntrySList(head) != b ||
        InterlockedFlushSList(head) != a || QueryDepthSList(head) || InterlockedPopEntrySList(head))
        ExitProcess(170);

    uintptr_t port = CreateIoCompletionPort(UINTPTR_MAX, 0, 0, 0);
    unsigned bytes, id, code;
    uintptr_t key, overlapped = 1;
    if (!port || CreateIoCompletionPort(UINTPTR_MAX, port, 0, 0) || GetLastError() != 87 ||
        CreateIoCompletionPort(0xffffffff, 0, 0, 0) || GetLastError() != 50 ||
        GetQueuedCompletionStatus(port, &bytes, &key, &overlapped, 5) ||
        GetLastError() != 258 || overlapped ||
        !PostQueuedCompletionStatus(port, 7, test_key, test_overlapped) ||
        !PostQueuedCompletionStatus(port, 0, 0, 0) ||
        !GetQueuedCompletionStatus(port, &bytes, &key, &overlapped, 0) ||
        bytes != 7 || key != test_key || overlapped != test_overlapped ||
        !GetQueuedCompletionStatus(port, &bytes, &key, &overlapped, 0) || bytes || key || overlapped)
        ExitProcess(171);

    struct { unsigned length; void *descriptor; int inherit; } attrs = {sizeof attrs, NULL, 0};
    uintptr_t timer = CreateWaitableTimerW(&attrs, 0, NULL);
    int64_t due = -200000; // Relative 20 ms, in 100 ns units.
    if (!timer || WaitForSingleObject(timer, 1) != 258 ||
        WaitForSingleObjectEx(timer, 0, 1) != UINT32_MAX || GetLastError() != 50 ||
        CreateWaitableTimerA(NULL, 0, "named") || GetLastError() != 50 ||
        SetWaitableTimer(timer, &due, -1, NULL, NULL, 0) || GetLastError() != 87 ||
        SetWaitableTimerEx(timer, &due, 0, a, NULL, NULL, 0) || GetLastError() != 50)
        ExitProcess(172);
    uintptr_t objects[2] = {port, timer};
    uintptr_t thread = CreateThread(NULL, 0, dispatch_worker, objects, 0, &id);
    uint64_t start = GetTickCount64();
    if (!thread || !SetWaitableTimer(timer, &due, 0, NULL, NULL, 0) ||
        !GetQueuedCompletionStatus(port, &bytes, &key, &overlapped, 5000) ||
        GetTickCount64() < start + 20 || bytes != 91 || key != test_key ||
        overlapped != test_overlapped || WaitForSingleObject(thread, 5000) ||
        !GetExitCodeThread(thread, &code) || code || !CloseHandle(thread))
        ExitProcess(173);
    if (!SetWaitableTimerEx(timer, &due, 10, NULL, NULL, NULL, 0) ||
        WaitForSingleObject(timer, 5000) || WaitForSingleObject(timer, 5000))
        ExitProcess(174);
    due = -600000000;
    if (!SetWaitableTimer(timer, &due, 0, NULL, NULL, 0) || !CancelWaitableTimer(timer) ||
        WaitForSingleObject(timer, 2) != 258 || !CloseHandle(timer) ||
        WaitForSingleObject(timer, 0) != UINT32_MAX || GetLastError() != 6 ||
        !CloseHandle(port) || PostQueuedCompletionStatus(port, 9, 0, 0) || GetLastError() != 6)
        ExitProcess(175);

    timer = CreateWaitableTimerA(NULL, 1, NULL);
    due = 1; // An absolute FILETIME already in the past.
    if (!timer || !SetWaitableTimer(timer, &due, 0, NULL, NULL, 0) ||
        !CancelWaitableTimer(timer) || WaitForSingleObject(timer, 0) ||
        WaitForSingleObject(timer, 0) || !CloseHandle(timer) || CloseHandle(timer) ||
        GetLastError() != 6)
        ExitProcess(176);
}
