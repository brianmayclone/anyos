// Exercise application-posted packets and timer waits in the Win64 guest.
// The key and overlapped fields are opaque and must survive at full width.
IMPORT void Sleep(unsigned);
IMPORT uint64_t GetTickCount64(void);
IMPORT uintptr_t CreateIoCompletionPort(uintptr_t, uintptr_t, uintptr_t, unsigned);
IMPORT int PostQueuedCompletionStatus(uintptr_t, unsigned, uintptr_t, uintptr_t);
typedef struct {
    uintptr_t key, overlapped, internal;
    unsigned bytes;
} CompletionEntry;
IMPORT int GetQueuedCompletionStatusEx(uintptr_t, CompletionEntry *, unsigned, unsigned *, unsigned, int);
IMPORT int GetQueuedCompletionStatus(uintptr_t, unsigned *, uintptr_t *, uintptr_t *, unsigned);
IMPORT uintptr_t CreateWaitableTimerA(const void *, int, const char *);
IMPORT uintptr_t CreateWaitableTimerW(const void *, int, const Unit *);
IMPORT int SetWaitableTimer(uintptr_t, const int64_t *, int, void *, void *, int);
IMPORT int SetWaitableTimerEx(uintptr_t, const int64_t *, int, void *, void *, void *, unsigned);
IMPORT int CancelWaitableTimer(uintptr_t);
IMPORT unsigned WaitForSingleObjectEx(uintptr_t, unsigned, int);
IMPORT unsigned WaitForMultipleObjectsEx(unsigned, const uintptr_t *, int, unsigned, int);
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

static unsigned signal_last(void *arg) {
    Sleep(20);
    return !SetEvent(((uintptr_t *)arg)[2]);
}

int test_wait_all(void) {
    uintptr_t h[] = {
        CreateEventExW(NULL, NULL, 2, 0x100002),
        CreateEventExW(NULL, NULL, 3, 0x100002),
        CreateEventExW(NULL, NULL, 0, 0x100002),
    };
    if (!h[0] || !h[1] || !h[2] ||
        WaitForMultipleObjectsEx(3,h,1,5,0) != 258 ||
        WaitForSingleObject(h[0],0) || !SetEvent(h[0]))
        return 1;
    unsigned tid;
    uintptr_t worker = CreateThread(NULL,0,signal_last,h,0,&tid);
    if (!worker || WaitForMultipleObjectsEx(3,h,1,5000,0) ||
        WaitForSingleObject(h[0],0) != 258 || WaitForSingleObject(h[1],0) ||
        WaitForSingleObject(h[2],0) != 258 || WaitForSingleObject(worker,5000) ||
        !CloseHandle(worker)) return 2;
    uintptr_t self = GetCurrentProcess(), pair[] = {h[0],0};
    if (!SetEvent(h[0]) || !DuplicateHandle(self,h[0],self,&pair[1],0,0,2) ||
        WaitForMultipleObjectsEx(2,pair,1,0,0) != UINT32_MAX || GetLastError() != 87 ||
        !CloseHandle(pair[1]) || !DuplicateHandle(self,h[1],self,&pair[1],2,0,0) ||
        WaitForMultipleObjectsEx(2,pair,1,0,0) != UINT32_MAX || GetLastError() != 5 ||
        !CloseHandle(pair[1]) || WaitForMultipleObjectsEx(2,pair,1,0,0) != UINT32_MAX ||
        GetLastError() != 6) return 3;
    pair[1] = CreateMutexExW(NULL,NULL,1,0x100000);
    if (!pair[1] || WaitForMultipleObjectsEx(2,pair,1,UINT32_MAX,0) ||
        WaitForSingleObject(h[0],0) != 258 || !ReleaseMutex(pair[1]) ||
        !ReleaseMutex(pair[1]) || ReleaseMutex(pair[1]) || !CloseHandle(pair[1])) return 4;
    for (unsigned i = 0; i < 3; ++i) if (!CloseHandle(h[i])) return 5;
    return 0;
}

static void test_alertable_wait(void) {
    uintptr_t handles[3];
    for (unsigned i = 0; i < 3; ++i) {
        handles[i] = CreateEventExW(NULL, NULL, 0, 0x100002);
        if (!handles[i])
            ExitProcess(231);
    }
    uintptr_t ole = LoadLibraryA("ole32.dll");
    unsigned (*init)(void *, unsigned) = GetProcAddress(ole, "CoInitializeEx");
    void (*uninit)(void) = GetProcAddress(ole, "CoUninitialize");
    unsigned (*co_wait)(unsigned, unsigned, unsigned, const uintptr_t *, unsigned *) =
        GetProcAddress(ole, "CoWaitForMultipleHandles");
    unsigned index;
    if (!ole || !init || !uninit || !co_wait || init(NULL, 2) > 1 ||
        co_wait(32, 0, 3, handles, &index) != 0x80070057 ||
        co_wait(0, 0, 0, handles, &index) != 0x80010120 ||
        co_wait(0, 5, 3, handles, &index) != 0x80010115 ||
        !SetEvent(handles[2]) || co_wait(0, 100, 3, handles, &index) || index != 2 ||
        co_wait(2, 0, 3, handles, &index) != 0x80010115 ||
        !SetEvent(handles[0]) || !SetEvent(handles[1]) ||
        co_wait(1, 100, 2, handles, &index) || index) ExitProcess(2301);
    uninit();
    uintptr_t winmm = LoadLibraryA("winmm.dll");
    unsigned (*media_time)(void) = GetProcAddress(winmm, "timeGetTime");
    if (!winmm || !media_time) ExitProcess(232);
    unsigned before = (unsigned)GetTickCount64();
    unsigned media_start = media_time();
    if (media_start - before > (unsigned)GetTickCount64() - before) ExitProcess(232);
    uint64_t start = GetTickCount64();
    if (WaitForMultipleObjectsEx(3, handles, 0, 10, 1) != 258 ||
        GetTickCount64() - start < 10 || media_time() - media_start < 10 ||
        !SetEvent(handles[2]) || !SetEvent(handles[1]) ||
        WaitForMultipleObjectsEx(3, handles, 0, 0, 1) != 1 ||
        WaitForMultipleObjectsEx(3, handles, 0, 0, 1) != 2 ||
        WaitForSingleObjectEx(handles[2], 0, 1) != 258)
        ExitProcess(232);
    unsigned tid, code;
    uintptr_t worker = CreateThread(NULL, 0, signal_last, handles, 0, &tid);
    if (!worker || WaitForMultipleObjectsEx(3, handles, 0, UINT32_MAX, 1) != 2 ||
        WaitForSingleObjectEx(worker, 5000, 1) || !GetExitCodeThread(worker, &code) ||
        code || !CloseHandle(worker))
        ExitProcess(233);
    for (unsigned i = 0; i < 3; ++i)
        if (!CloseHandle(handles[i]))
            ExitProcess(234);
}

#include "windows_overlapped.h"

static void test_dispatch(void) {
    test_alertable_wait();
    test_disk_completion();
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

    CompletionEntry batch[2];
    unsigned removed = 9;
    if (GetQueuedCompletionStatusEx(port, batch, 0, &removed, 0, 0) || GetLastError() != 87 ||
        GetQueuedCompletionStatusEx(port, NULL, 1, &removed, 0, 0) || GetLastError() != 87 ||
        GetQueuedCompletionStatusEx(port, batch, 2, &removed, 1, 1) || removed || GetLastError() != 258 ||
        !PostQueuedCompletionStatus(port, 7, test_key, test_overlapped) ||
        !PostQueuedCompletionStatus(port, 0, 0, 0) ||
        !PostQueuedCompletionStatus(port, 9, test_key, 1) ||
        !GetQueuedCompletionStatusEx(port, batch, 2, &removed, 0, 0) || removed != 2 ||
        batch[0].bytes != 7 || batch[0].key != test_key || batch[0].overlapped != test_overlapped ||
        batch[0].internal || batch[1].bytes || batch[1].key || batch[1].overlapped || batch[1].internal ||
        !GetQueuedCompletionStatus(port, &bytes, &key, &overlapped, 0) ||
        bytes != 9 || key != test_key || overlapped != 1)
        ExitProcess(1711);

    struct { unsigned length; void *descriptor; int inherit; } attrs = {sizeof attrs, NULL, 0};
    uintptr_t timer = CreateWaitableTimerW(&attrs, 0, NULL);
    int64_t due = -200000; // Relative 20 ms, in 100 ns units.
    if (!timer || WaitForSingleObject(timer, 1) != 258 ||
        WaitForSingleObjectEx(timer, 0, 1) != 258 ||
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

typedef struct {
    uintptr_t h;
    unsigned message;
    uintptr_t w, l;
    unsigned time;
    int x, y;
    unsigned reserved;
} ProbeMessage;
IMPORT unsigned GetCurrentThreadId(void);
IMPORT unsigned GetCurrentProcessId(void);
IMPORT unsigned GetWindowThreadProcessId(uintptr_t, unsigned *);
IMPORT uint16_t RegisterClassExW(const void *);
IMPORT uintptr_t CreateWindowExW(unsigned, uintptr_t, const Unit *, unsigned, int, int,
                                 int, int, uintptr_t, uintptr_t, uintptr_t, void *);
IMPORT int DestroyWindow(uintptr_t);
IMPORT int PostThreadMessageW(unsigned, unsigned, uintptr_t, uintptr_t);
IMPORT int PostMessageW(uintptr_t, unsigned, uintptr_t, uintptr_t);
IMPORT int PeekMessageW(ProbeMessage *, uintptr_t, unsigned, unsigned, unsigned);
IMPORT int GetMessageW(ProbeMessage *, uintptr_t, unsigned, unsigned);
IMPORT uintptr_t DispatchMessageW(const ProbeMessage *);
IMPORT unsigned MsgWaitForMultipleObjectsEx(unsigned, const uintptr_t *, unsigned, unsigned, unsigned);
IMPORT unsigned MsgWaitForMultipleObjects(unsigned, const uintptr_t *, int, unsigned, unsigned);

static uintptr_t window_proc(uintptr_t h, unsigned message, uintptr_t w, uintptr_t l) {
    (void)h;
    return message == 0x401 ? w + l : message == 0x81;
}
#include "windows_window_data.h"
int test_visible_window_data(void) { return test_window_data(1); }
#include "windows_raw_input.h"
IMPORT int ShowWindow(uintptr_t, int);
IMPORT uintptr_t GetStdHandle(unsigned);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
#include "windows_link64.h"
IMPORT int ToUnicodeEx(unsigned, unsigned, const unsigned char *, uint16_t *, int, unsigned, uintptr_t);
IMPORT int ToUnicode(unsigned, unsigned, const unsigned char *, uint16_t *, int, unsigned);
static int test_keyboard_text(void) {
    static unsigned char keys[256];
    uint16_t out[] = {0, 0xaaaau};
    if (ToUnicode('A', 30, keys, out, 1, 0) != 1 || out[0] != 'a' ||
        ToUnicode('A', 0x801e, keys, out, 1, 0) || ToUnicode(0x72, 0, keys, out, 1, 0))
        return 0;
    keys[0x10] = 128;
    if (ToUnicodeEx('1', 2, keys, out, 1, 4, 0x040c040c) != 1 || out[0] != '1' ||
        ToUnicodeEx('A', 30, keys, out, 1, 4, 0x04090409) != 1 || out[0] != 'A')
        return 0;
    keys[0x14] = 1;
    if (ToUnicode('A', 30, keys, out, 1, 0) != 1 || out[0] != 'a')
        return 0;
    keys[0x10] = keys[0x14] = 0;
    keys[0x11] = keys[0x12] = 128;
    return ToUnicodeEx('Q', 16, keys, out, 1, 0, 0x04070407) == 1 &&
           out[0] == '@' && out[1] == 0xaaaau;
}
IMPORT unsigned GetMessagePos(void);
int test_raw_window(void) {
    if (!test_keyboard_text()) return 75;
    static const uintptr_t wc[10] = {80, (uintptr_t)window_proc, 0, 0, 0, 0, 0, 0, (uintptr_t)L"WXE64Raw", 0};
    uint16_t atom = RegisterClassExW(wc);
    uintptr_t h = CreateWindowExW(0, atom, L"Raw input", 0x90000000, 0, 0, 360, 140, 0, 0, 0, NULL);
    if (!atom || !h || !raw_registration_test(h, 1))
        return 71;
    ShowWindow(h, 5);
    unsigned n;
    WriteFile(GetStdHandle(-11), "WXE_RAW_READY\n", 14, &n, NULL);
    for (unsigned i = 0; i < 8000 && raw_buttons != 3; ++i) {
        ProbeMessage msg;
        if (PeekMessageW(&msg, 0, 0, 0, 1)) {
            if (msg.message == 0xff) {
                if (GetMessagePos() != ((uint16_t)msg.x | ((unsigned)msg.y << 16)) ||
                    (!msg.x && !msg.y) || msg.h != h || !raw_message_test(h, msg.l))
                    return 72;
            } else {
                DispatchMessageW(&msg);
            }
        } else {
            Sleep(5);
        }
    }
    if (raw_buttons != 3 || !DestroyWindow(h) ||
        GetRegisteredRawInputDevices(NULL, &n, sizeof(ProbeRawDevice)) || n)
        return 73;
    return 74;
}
static unsigned message_worker(void *arg) {
    return !PostThreadMessageW(*(unsigned *)arg, 0x402, test_key, test_overlapped);
}

static unsigned helper_events;
static uintptr_t helper_proc(uintptr_t h, unsigned message, uintptr_t w, uintptr_t l) {
    if (message == 0x81 || message == 1) {
        const uintptr_t *args = (const uintptr_t *)l;
        if (h && args && args[0] == test_key && !args[3] &&
            args[4] == ((uintptr_t)0x80023 << 32 | 0x8000f) &&
            args[5] == ((uintptr_t)(unsigned)-20 << 32 | 0x8001f) &&
            (unsigned)args[6] == 0x80000000 && (unsigned)args[9] == 0x08000000)
            helper_events |= message == 1 ? 2 : 1;
    }
    if (message == 2) helper_events |= 4;
    if (message == 0x82) helper_events |= 8;
    return window_proc(h, message, w, l);
}

static int test_hidden_popup(uintptr_t user, int (*remove_class)(const Unit *, uintptr_t)) {
    static const uintptr_t wc[10] = {80, (uintptr_t)helper_proc, 0, 0, 0, 0, 0, 0,
                                     (uintptr_t)L"WXE64HiddenPopup", 0};
    int (*visible)(uintptr_t) = GetProcAddress(user, "IsWindowVisible");
    int (*client)(uintptr_t, int *) = GetProcAddress(user, "GetClientRect");
    int (*window)(uintptr_t, int *) = GetProcAddress(user, "GetWindowRect");
    uintptr_t (*dc)(uintptr_t) = GetProcAddress(user, "GetDC");
    uint16_t atom = RegisterClassExW(wc);
    if (!atom || !visible || !client || !window || !dc ||
        CreateWindowExW(0x08000000, atom, NULL, 0x90000000, 0, 0, 0x80023, 0x8000f, 0, 0, 0, NULL) ||
        CreateWindowExW(0, atom, NULL, 0x80000000, 0, 0, 0x80023, 0x8000f, 0, 0, 0, NULL))
        return 0;
    int (*info)(uintptr_t, const Unit *, uintptr_t *) = GetProcAddress(user, "GetClassInfoExW");
    uintptr_t cls[10];
    cls[0] = 80;
    if (!info || info(1, (const Unit *)(uintptr_t)atom, cls) || GetLastError() != 1411 ||
        !info(0, (const Unit *)L"wxe64hiddenpopup", cls) || cls[0] != 80 ||
        cls[1] != (uintptr_t)helper_proc || !cls[8] || *(const Unit *)cls[8] != 'W' ||
        !info(0, (const Unit *)(uintptr_t)atom, cls))
        return 0;
    helper_events = 0;
    uintptr_t h = CreateWindowExW(0x08000000, (uintptr_t)L"WXE64HiddenPopup", L"", 0x80000000,
                                  -20, 0x8001f, 0x80023, 0x8000f, 0, 0, 0, (void *)test_key);
    ProbeMessage msg;
    int r[4];
    int (*listen)(uintptr_t) = GetProcAddress(user, "AddClipboardFormatListener");
    int (*unlisten)(uintptr_t) = GetProcAddress(user, "RemoveClipboardFormatListener");
    unsigned (*sequence)(void) = GetProcAddress(user, "GetClipboardSequenceNumber");
    if (!listen || !unlisten || !sequence || !sequence() || listen(0) || GetLastError() != 1400 ||
        !listen(h) || listen(h) || !unlisten(h) || unlisten(h) || !listen(h))
        return 0;
    int (*unicode)(uintptr_t) = GetProcAddress(user, "IsWindowUnicode");
    uint16_t (*register_a)(const void *) = GetProcAddress(user, "RegisterClassExA");
    static const uintptr_t ansi[10] = {80, (uintptr_t)window_proc, 0, 0, 0, 0, 0, 0,
                                       (uintptr_t)"WXE64Ansi", 0};
    uint16_t a = register_a ? register_a(ansi) : 0;
    uintptr_t peer = a ? CreateWindowExW(0, a, L"", 0, 0, 0, 0, 0, UINTPTR_MAX - 2, 0, 0, NULL) : 0;
    if (!unicode || !unicode(h) || !peer || unicode(peer) || !DestroyWindow(peer) ||
        !remove_class((const Unit *)(uintptr_t)a, 0) || unicode(peer) || GetLastError() != 1400)
        return 0;
    int (*pointer_watch)(uintptr_t, int) = GetProcAddress(user, "RegisterPointerDeviceNotifications");
    if (!pointer_watch || pointer_watch(0, 0) || GetLastError() != 1400 ||
        !pointer_watch(h, 0) || !pointer_watch(h, 1) || PeekMessageW(&msg, h, 0x238, 0x23a, 1))
        return 0;
    uintptr_t wts = LoadLibraryA("wtsapi32.dll");
    int (*watch)(uintptr_t, unsigned) = GetProcAddress(wts, "WTSRegisterSessionNotification");
    int (*unwatch)(uintptr_t) = GetProcAddress(wts, "WTSUnRegisterSessionNotification");
    int (*watch_ex)(uintptr_t, uintptr_t, unsigned) = GetProcAddress(wts, "WTSRegisterSessionNotificationEx");
    int (*unwatch_ex)(uintptr_t, uintptr_t) = GetProcAddress(wts, "WTSUnRegisterSessionNotificationEx");
    if (!wts || !watch || !unwatch || !watch_ex || !unwatch_ex ||
        watch(0, 0) || GetLastError() != 1400 || watch(h, 2) || GetLastError() != 87 ||
        watch(h, 1) || GetLastError() != 50 || watch_ex(1, h, 0) || GetLastError() != 50 ||
        !watch(h, 0) || !watch(h, 0) || PeekMessageW(&msg, h, 0x2b1, 0x2b1, 1) ||
        !unwatch_ex(0, h) || unwatch(h) || !watch_ex(0, h, 0))
        return 0;
    // Every live window has a DC. Without pixels it still reports the raster
    // capabilities of the display and is released exactly once.
    int (*release)(uintptr_t, uintptr_t) = GetProcAddress(user, "ReleaseDC");
    int (*caps)(uintptr_t, int) = GetProcAddress(LoadLibraryA("gdi32.dll"), "GetDeviceCaps");
    uintptr_t metric = dc(h);
    if (!release || !caps || !metric || caps(metric, 2) != 1 || (caps(metric, 38) & 0x101) != 1 ||
        !release(h, metric) || release(h, metric))
        return 0;
    if (!h || helper_events != 3 || !valid_window(h) || !client(h, r) ||
        r[0] || r[1] || r[2] != 0x80023 || r[3] != 0x8000f ||
        !window(h, r) || r[0] != -20 || r[1] != 0x8001f ||
        r[2] != 0x80023-20 || r[3] != 0x8001f+0x8000f ||
        visible(h) || ShowWindow(h, 5) || visible(h) ||
        !PostMessageW(h, 0x401, test_key, 7) || !PeekMessageW(&msg, h, 0x401, 0x401, 1) ||
        DispatchMessageW(&msg) != test_key + 7 || !DestroyWindow(h) ||
        helper_events != 15 || valid_window(h) || dc(h) || unlisten(h) || pointer_watch(h, 0) || unwatch(h) || GetLastError() != 1400)
        return 0;
    return remove_class((const Unit *)(uintptr_t)atom, 0) &&
           !info(0, (const Unit *)(uintptr_t)atom, cls) && GetLastError() == 1411;
}

static void test_messages(void) {
    if (!test_window_data(0))
        ExitProcess(453);
    static const uintptr_t wc[10] = {80, (uintptr_t)window_proc, 0, 0, 0, 0, 0, 0, (uintptr_t)L"WXE64Queue", 0};
    uint16_t atom = RegisterClassExW(wc);
    uintptr_t hwnd = CreateWindowExW(0, atom, L"worker", 0, 0, 0, 0, 0, UINTPTR_MAX - 2, 0, 0, NULL);
    unsigned pid, self = GetCurrentThreadId();
    if (!atom || !hwnd || GetWindowThreadProcessId(hwnd, &pid) != self || pid != GetCurrentProcessId() ||
        !raw_registration_test(hwnd, 0) || !PostMessageW(hwnd, 0x401, test_key, 7) || MsgWaitForMultipleObjects(0, NULL, 0, 0, 1) != 258 ||
        MsgWaitForMultipleObjectsEx(0, NULL, 0, 8, 0))
        ExitProcess(192);
    ProbeMessage msg;
    if (!PeekMessageW(&msg, hwnd, 0, 0, 0) || msg.message != 0x401 || msg.w != test_key ||
        MsgWaitForMultipleObjectsEx(0, NULL, 0, 8, 0) != 258 ||
        MsgWaitForMultipleObjectsEx(0, NULL, 0, 8, 4) ||
        GetMessageW(&msg, hwnd, 0, 0) != 1 || DispatchMessageW(&msg) != test_key + 7 ||
        PeekMessageW(&msg, hwnd, 0, 0, 1) || !DestroyWindow(hwnd) ||
        GetWindowThreadProcessId(hwnd, NULL) || GetLastError() != 1400)
        ExitProcess(193);
    uintptr_t handles[2] = {CreateEventExW(NULL, NULL, 0, 0x100002),
                            CreateEventExW(NULL, NULL, 2, 0x100002)};
    if (!handles[0] || !handles[1] || MsgWaitForMultipleObjects(2, handles, 0, 20, 8) != 1 ||
        MsgWaitForMultipleObjects(2, handles, 0, 2, 8) != 258 ||
        MsgWaitForMultipleObjectsEx(2, handles, 0, 8, 1) != UINT32_MAX || GetLastError() != 50 ||
        MsgWaitForMultipleObjectsEx(64, handles, 0, 8, 0) != UINT32_MAX || GetLastError() != 87)
        ExitProcess(194);
    // MWMO_ALERTABLE with an empty APC queue must still block or wake
    // on normal inputs. An automatic event is consumed exactly once.
    if (!SetEvent(handles[1]) || MsgWaitForMultipleObjectsEx(2, handles, 20, 8, 2) != 1 ||
        MsgWaitForMultipleObjectsEx(2, handles, 2, 8, 2) != 258 ||
        !PostThreadMessageW(self, 0x403, 0, 0) ||
        MsgWaitForMultipleObjectsEx(2, handles, 20, 8, 2) != 2 ||
        !PeekMessageW(&msg, UINTPTR_MAX, 0x403, 0x403, 1))
        ExitProcess(197);
    unsigned id, code;
    uintptr_t thread = CreateThread(NULL, 0, message_worker, &self, 0, &id);
    if (!thread || MsgWaitForMultipleObjects(2, handles, 0, 5000, 8) != 2 ||
        !PeekMessageW(&msg, UINTPTR_MAX, 0x402, 0x402, 1) ||
        msg.h || msg.w != test_key || msg.l != test_overlapped ||
        WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) || code ||
        !CloseHandle(thread) || !CloseHandle(handles[0]) || !CloseHandle(handles[1]))
        ExitProcess(195);
    // A live message-only window holds its class. Test both name
    // encodings and the atom path before reusing a freed slot.
    uintptr_t user = LoadLibraryA("user32.dll");
    int (*remove_w)(const Unit *, uintptr_t) = GetProcAddress(user, "UnregisterClassW");
    int (*remove_a)(const char *, uintptr_t) = GetProcAddress(user, "UnregisterClassA");
    hwnd = CreateWindowExW(0, atom, L"worker", 0, 0, 0, 0, 0, UINTPTR_MAX - 2, 0, 0, NULL);
    if (!user || !remove_w || !remove_a || !hwnd ||
        remove_w((const Unit *)(uintptr_t)atom, 0) || GetLastError() != 1412 ||
        !DestroyWindow(hwnd) || remove_w(L"WXE64Queue", 1ull << 32) || GetLastError() != 1411 ||
        !remove_a("wxe64queue", 0) ||
        remove_w(L"WXE64Queue", 0) || GetLastError() != 1411 ||
        RegisterClassExW(wc) != atom || !remove_w((const Unit *)(uintptr_t)atom, 0) ||
        remove_a((const char *)(uintptr_t)atom, 0) || GetLastError() != 1411)
        ExitProcess(452);
    if (!test_hidden_popup(user, remove_w))
        ExitProcess(454);
}

IMPORT void GetLocalTime(Unit *);
IMPORT void GetSystemTime(Unit *);
IMPORT int FileTimeToSystemTime(const int64_t *, Unit *);
IMPORT int SystemTimeToFileTime(const Unit *, int64_t *);
IMPORT unsigned GetTimeZoneInformation(int *);
IMPORT int SystemTimeToTzSpecificLocalTime(const int *, const Unit *, Unit *);
IMPORT int TzSpecificLocalTimeToSystemTime(const int *, const Unit *, Unit *);
IMPORT int QueryUnbiasedInterruptTime(uint64_t *);

static void test_calendar_locale(void) {
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    int (*info)(const Unit *, unsigned, const Unit *, unsigned, Unit *, int, unsigned *) =
        GetProcAddress(module, "GetCalendarInfoEx");
    Unit data[32];
    unsigned value = 0;
    if (!info || info(L"de-DE", 1, NULL, 0x17, NULL, 0, NULL) != 5 ||
        info(L"de-DE", 1, NULL, 0x17, data, 5, NULL) != 5 ||
        data[0] != 'M' || data[1] != 0xe4 || data[2] != 'r' || data[3] != 'z' || data[4] ||
        info(L"en-US", 1, NULL, 7, data, 6, NULL) || GetLastError() != 122 ||
        info(L"en-US", 1, NULL, 7, data, 7, NULL) != 7 || data[0] != 'M' || data[6] ||
        info(L"en-GB", 1, NULL, 5, data, 32, NULL) != 11 || data[0] != 'd' ||
        info(NULL, 1, NULL, 0x21, data, 1, NULL) != 1 || data[0] ||
        info(L"de-DE", 1, NULL, 0x20000001, NULL, 0, &value) != 2 || value != 1 ||
        info(L"de-DE", 1, NULL, 0x20000001, data, 32, &value) || GetLastError() != 87 ||
        info(L"en-US", 1, NULL, 0xffff, data, 32, NULL) || GetLastError() != 1004)
        ExitProcess(381);
    int (*locale)(const Unit *, unsigned, Unit *, int) = GetProcAddress(module, "GetLocaleInfoEx");
    if (!locale || locale(L"en-US", 0x20001009, (Unit *)&value, 2) != 2 || value != 1 ||
        locale(L"en-US", 0x25, data, 2) != 2 || data[0] != '0' || data[1] ||
        locale(L"de-DE", 0x25, data, 2) != 2 || data[0] != '1' || data[1] ||
        locale(L"en-GB", 0x20000022, (Unit *)&value, 2) != 2 || value != 1 ||
        locale(L"de-DE", 0x2000100a, (Unit *)&value, 2) != 2 || value != 9 ||
        locale(L"en-US", 0x2000100a, (Unit *)&value, 2) != 2 || value != 1 ||
        locale(L"en-US", 0x20001005, (Unit *)&value, 2) != 2 || value != 0 ||
        locale(L"de-DE", 0x20001014, (Unit *)&value, 2) != 2 || value != 1 ||
        locale(L"de-DE", 0x1009, data, 1) || GetLastError() != 122)
        ExitProcess(382);
}

static void test_calendar(void) {
    test_calendar_locale();
    Unit time[8], back[8], leap[8] = {2000, 2, 0, 29, 1, 41, 12, 150};
    int zone[43];
    int64_t ft = 0;
    uint64_t ticks;
    if (!FileTimeToSystemTime(&ft, time) || time[0] != 1601 || time[1] != 1 || time[2] != 1 ||
        time[3] != 1 || !SystemTimeToFileTime(leap, &ft) ||
        !FileTimeToSystemTime(&ft, time) || time[2] != 2 || time[3] != 29 || time[7] != 150)
        ExitProcess(211);
    leap[0] = 1900;
    if (SystemTimeToFileTime(leap, &ft) || GetLastError() != 87 ||
        GetTimeZoneInformation(zone) || zone[0] || !QueryUnbiasedInterruptTime(&ticks) || !ticks)
        ExitProcess(212);
    zone[0] = 120;
    if (!SystemTimeToTzSpecificLocalTime(zone, time, back) || back[3] != 28 || back[4] != 23 ||
        !TzSpecificLocalTimeToSystemTime(zone, back, time) || time[3] != 29 || time[4] != 1)
        ExitProcess(213);
    GetLocalTime(time);
    GetSystemTime(back);
    if (!SystemTimeToFileTime(time, &ft) || !SystemTimeToFileTime(back, &ft))
        ExitProcess(214);
}
