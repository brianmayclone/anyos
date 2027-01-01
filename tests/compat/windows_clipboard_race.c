// SPDX-License-Identifier: MIT
// Disposable offline anyOS only. Install race64.exe in /System/bin, then
// wxe run /System/bin/race64.exe smoke     2 pairs
// wxe run /System/bin/race64.exe short     2 terminated children
// wxe run /System/bin/race64.exe threads   150 pairs, two live workers at once
// wxe run /System/bin/race64.exe stop      50 children, one live at a time
// Only after checking the kernel has a concurrency guard before allocation:
// wxe run /System/bin/race64.exe burst300  one gated burst on an isolated guest
// wxe run /System/bin/race64.exe public    50 writes while a second process reads
// Then run largenative gd to check all bytes separately outside USER32.
// Except for public and its reader, the probe calls USER32's WXE transport directly. OpenClipboard would serialize writers
// inside one process. This tests the bridge, not the public clipboard lock.
#include <stdint.h>
typedef uintptr_t H;
typedef uint16_t W;
typedef unsigned U;
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(U);
API H CreateThread(void *, H, U (*)(void *), void *, U, U *);
API U WaitForSingleObject(H, U);
API int GetExitCodeThread(H, U *);
API int CloseHandle(H);
API H CreateEventW(void *, int, int, const W *);
API H OpenEventW(U, int, const W *);
API int SetEvent(H);
API int ResetEvent(H);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, void *, void *, void *);
API int TerminateProcess(H, U);
API int GetExitCodeProcess(H, U *);
API U GetModuleFileNameW(H, W *, U);
API const W *GetCommandLineW(void);
API void Sleep(U);
API H GetStdHandle(U);
API int WriteFile(H, const void *, U, U *, void *);
API U WxeClipboardText(U, W *, U);
API U WxeClipboardSequenceNumber(void);
API U GetTickCount(void);
API U GetLastError(void);
API H GetModuleHandleW(const W *);
API H GlobalAlloc(U, H);
API H GlobalSize(H);
API W *GlobalLock(H);
API int GlobalUnlock(H);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API U GetClipboardSequenceNumber(void);
API int OpenClipboard(H);
API int EmptyClipboard(void);
API H GetClipboardData(U);
API H SetClipboardData(U, H);
API int CloseClipboard(void);

enum { LIMIT = 1024 * 1024, WAIT_MS = 15000, TIMEOUT = 258, KILLED = 73 };
static W a[LIMIT], b[LIMIT], actual[LIMIT];
static H gate, ready[2], started, finished;
static const W start_name[] = L"anyOS.ClipboardRace.Start";
static const W finish_name[] = L"anyOS.ClipboardRace.Finish";
static H process[4];
static void fail(U line) {
    if (process[0]) TerminateProcess(process[0], 91);
    ExitProcess(line);
}
#define CHECK(c) do { if (!(c)) fail(__LINE__); } while (0)

static void report(char *s, U n) {
    U count = 0, written;
    while (s[count]) ++count;
    for (U i = 1; i <= 3; ++i, n /= 10) s[count-1-i] = '0' + n % 10;
    CHECK(WriteFile(GetStdHandle((U)-11), s, count, &written, 0) && written == count);
}

static void fill(W *buf, U seed) {
    for (U i = 0; i < LIMIT; ++i) buf[i] = '!' + (i + seed) % 90;
}

// Distinct buffers differ at every offset. Accept only one complete pattern.
static void verify(const W *first, const W *second) {
    CHECK(WxeClipboardText(0, actual, LIMIT) == LIMIT);
    const W *wanted = actual[0] == first[0] ? first : second;
    for (U i = 0; i < LIMIT; ++i) CHECK(actual[i] == wanted[i]);
}

static U writer(void *arg) {
    W *buf = arg;
    if (!SetEvent(ready[buf == b]) || WaitForSingleObject(gate, WAIT_MS)) return 1;
    // The returned sequence can be zero when both transfers succeeded.
    WxeClipboardText(1, buf, LIMIT);
    return 17;
}

static void pairs(U rounds) {
    CHECK((gate = CreateEventW(0, 1, 0, 0)));
    for (U j = 0; j < 2; ++j) CHECK((ready[j] = CreateEventW(0, 0, 0, 0)));
    for (U i = 0; i < rounds; ++i) {
        H threads[2];
        fill(a, i * 2);
        fill(b, i * 2 + 1);
        CHECK(ResetEvent(gate));
        for (U j = 0; j < 2; ++j)
            CHECK((threads[j] = CreateThread(0, 0, writer, j ? b : a, 0, 0)));
        for (U j = 0; j < 2; ++j) CHECK(!WaitForSingleObject(ready[j], WAIT_MS));
        U before = WxeClipboardSequenceNumber();
        CHECK(before && SetEvent(gate));
        for (U j = 0; j < 2; ++j) {
            U code;
            CHECK(!WaitForSingleObject(threads[j], WAIT_MS));
            CHECK(GetExitCodeThread(threads[j], &code) && code == 17);
            CHECK(CloseHandle(threads[j]));
        }
        // The guard can reject a concurrent writer. Neither a stale
        // clipboard nor two rejected writes should pass.
        U published = WxeClipboardSequenceNumber() - before;
        CHECK(published == 1 || published == 2);
        verify(a, b);
    }
    CHECK(CloseHandle(gate) && CloseHandle(ready[0]) && CloseHandle(ready[1]));
    static char total[] = "CLIP_THREADS 000\n";
    report(total, rounds * 2);
}

// Two immutable payloads shared by all threads. No per-thread MiB buffer.
// Use a single event and a bounded readiness wait to avoid handle pressure.
enum { BURST = 300 };
static U waiting;
static U burst_writer(void *buf) {
    __atomic_fetch_add(&waiting, 1, __ATOMIC_RELEASE);
    if (WaitForSingleObject(gate, 60000)) return 1;
    WxeClipboardText(1, buf, LIMIT);
    return 17;
}

static void burst(void) {
    static H workers[BURST];
    static char count[] = "CLIP_CREATED 000\n", wrote[] = "CLIP_PUBLISHED 000\n";
    fill(a, 0);
    CHECK(WxeClipboardText(1, a, LIMIT));
    fill(a, 1);
    fill(b, 2);
    CHECK((gate = CreateEventW(0, 1, 0, 0)));
    U n = 0;
    for (; n < BURST; ++n) {
        workers[n] = CreateThread(0, 65536, burst_writer, n % 2 ? a : b, 0, 0);
        if (!workers[n]) break;
    }
    report(count, n);
    for (U j = 0; j < 3000 && __atomic_load_n(&waiting, __ATOMIC_ACQUIRE) != n; ++j)
        Sleep(5);
    CHECK(__atomic_load_n(&waiting, __ATOMIC_ACQUIRE) == n);
    U before = WxeClipboardSequenceNumber();
    CHECK(before && SetEvent(gate));
    for (U j = 0; j < n; ++j) {
        U code;
        CHECK(!WaitForSingleObject(workers[j], WAIT_MS));
        CHECK(GetExitCodeThread(workers[j], &code) && code == 17);
        CHECK(CloseHandle(workers[j]));
    }
    CHECK(CloseHandle(gate));
    U published = WxeClipboardSequenceNumber() - before;
    report(wrote, published);
    CHECK(published && published <= n);
    verify(a, b);
    fill(a, 3);
    CHECK(WxeClipboardText(1, a, LIMIT));
    verify(a, a);
    CHECK(n == BURST);
}

static U child_writer(void *unused) {
    (void)unused;
    CHECK(SetEvent(started));
    WxeClipboardText(1, b, LIMIT);
    CHECK(SetEvent(finished));
    return 19;
}

static void child(void) {
    started = OpenEventW(2, 0, start_name);
    finished = OpenEventW(2, 0, finish_name);
    CHECK(started && finished);
    fill(b, 89);
    H worker = CreateThread(0, 0, child_writer, 0, 0, 0);
    CHECK(worker && !WaitForSingleObject(worker, WAIT_MS));
    Sleep(WAIT_MS);
    ExitProcess(92);
}

static void stop(U rounds) {
    W path[260];
    U len = GetModuleFileNameW(0, path, 260);
    CHECK(len && len < 260);
    started = CreateEventW(0, 1, 0, start_name);
    finished = CreateEventW(0, 1, 0, finish_name);
    CHECK(started && finished);
    fill(b, 89);
    fill(a, 0);
    CHECK(WxeClipboardText(1, a, LIMIT));
    verify(a, a);
    U interrupted = 0;
    for (U i = 0; i < rounds; ++i) {
        static H startup[13];
        static W line[] = L"race64.exe child";
        startup[0] = sizeof startup;
        CHECK(ResetEvent(started) && ResetEvent(finished));
        CHECK(CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, process));
        CHECK(!WaitForSingleObject(started, WAIT_MS));
        // A diagnostic kernel can widen the interval after the transfer
        // starts to 250 ms. Match the precise phase against its serial log.
        Sleep(40 + i % 12);
        CHECK(TerminateProcess(process[0], KILLED));
        U code;
        CHECK(!WaitForSingleObject(process[0], WAIT_MS));
        CHECK(GetExitCodeProcess(process[0], &code) && code == KILLED);
        CHECK(CloseHandle(process[1]) && CloseHandle(process[0]));
        process[0] = 0;
        U result = WaitForSingleObject(finished, 0);
        CHECK(result == 0 || result == TIMEOUT);
        interrupted += result == TIMEOUT;
        // An interrupted write may have committed. Neither outcome may tear.
        verify(a, b);
        fill(a, i + 1);
        CHECK(WxeClipboardText(1, a, LIMIT));
        verify(a, a);
    }
    CHECK(CloseHandle(started) && CloseHandle(finished));
    static char total[] = "CLIP_STOPPED 000\n", bracket[] = "CLIP_NO_RETURN_SIGNAL 000\n";
    report(total, rounds);
    report(bracket, interrupted);
    // Only the two signals bracket the call. Exact kill points need a trace.
    CHECK(interrupted);
}

// The final pattern is shared with native_clipboard_large.rs (gd).
// Earlier generations have both distinct tags and distinct bodies.
enum { WRITES = 50, UNICODE_TEXT = 13, ITEM_BYTES = (LIMIT + 1) * sizeof(W) };
static W value(U generation, U index) {
    if (!index || index == LIMIT - 1) return generation == WRITES ? 'd' : '!' + generation;
    return 'A' + (index + (generation == WRITES ? 0 : generation)) % 26;
}

static void reader(void) {
    started = OpenEventW(2, 0, start_name);
    finished = OpenEventW(0x100000, 0, finish_name);
    CHECK(started && finished);
    U before = GetClipboardSequenceNumber(), last = 0, seen = 0, begin = GetTickCount();
    CHECK(before);
    for (;;) {
        CHECK(GetTickCount() - begin < 60000);
        U done = WaitForSingleObject(finished, 0);
        CHECK(done == 0 || done == TIMEOUT);
        CHECK(OpenClipboard(0));
        H item = GetClipboardData(UNICODE_TEXT);
        // A busy bridge may refuse a read. Never accept a partial value.
        if (!item) {
            CHECK(done == TIMEOUT && GetLastError() == 5);
            CHECK(CloseClipboard() == 1);
            Sleep(1);
            continue;
        }
        CHECK(GlobalSize(item) >= ITEM_BYTES);
        const W *p = GlobalLock(item);
        CHECK(p);
        U current = p[0] == 'd' ? WRITES : (U)p[0] - '!';
        CHECK(current && current <= WRITES && current >= last && !p[LIMIT]);
        for (U j = 0; j < LIMIT; ++j) CHECK(p[j] == value(current, j));
        GlobalUnlock(item);
        CHECK(CloseClipboard() == 1);
        if (!last) CHECK(current == 1 && SetEvent(started));
        if (last != current) ++seen;
        last = current;
        if (!done) break;
    }
    CHECK(last == WRITES && seen >= 3);
    CHECK(GetClipboardSequenceNumber() - before == WRITES - 1);
    CHECK(CloseHandle(started) && CloseHandle(finished));
    ExitProcess(0);
}

static void public_writes(void) {
    static H startup[13];
    static W line[] = L"race64.exe reader";
    static char total[] = "CLIP_PUBLIC_CLOSE 000\n", final[] = "CLIP_PUBLIC_FINAL 000\n";
    W path[260];
    U len = GetModuleFileNameW(0, path, 260);
    CHECK(len && len < 260);
    H win = CreateWindowExW(0, L"STATIC", L"Clipboard", 0x80000000u, 0, 0, 10, 10,
                            0, 0, GetModuleHandleW(0), 0);
    CHECK(win);
    started = CreateEventW(0, 1, 0, start_name);
    finished = CreateEventW(0, 1, 0, finish_name);
    CHECK(started && finished);
    for (U i = 1; i <= WRITES; ++i) {
        H item = GlobalAlloc(2, ITEM_BYTES);
        CHECK(item);
        W *p = GlobalLock(item);
        CHECK(p);
        for (U j = 0; j < LIMIT; ++j) p[j] = value(i, j);
        p[LIMIT] = 0;
        GlobalUnlock(item);
        CHECK(OpenClipboard(win) && EmptyClipboard());
        CHECK(SetClipboardData(UNICODE_TEXT, item) == item);
        CHECK(CloseClipboard() == 1);
        if (i == 1) {
            startup[0] = sizeof startup;
            CHECK(CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, process));
            CHECK(!WaitForSingleObject(started, WAIT_MS));
        }
    }
    report(total, WRITES);
    CHECK(SetEvent(finished) && !WaitForSingleObject(process[0], WAIT_MS));
    U code;
    CHECK(GetExitCodeProcess(process[0], &code) && !code);
    CHECK(CloseHandle(process[1]) && CloseHandle(process[0]));
    process[0] = 0;
    CHECK(CloseHandle(started) && CloseHandle(finished) && DestroyWindow(win));
    report(final, WRITES);
}

static int is(const W *p, const W *s) {
    while (*p && *p == *s) ++p, ++s;
    return *p == *s;
}

void entry(void) {
    const W *mode = 0;
    for (const W *p = GetCommandLineW(); *p; ++p) if (*p == ' ') mode = p + 1;
    CHECK(mode);
    if (is(mode, L"child")) child();
    if (is(mode, L"threads")) pairs(150);
    else if (is(mode, L"public")) public_writes();
    else if (is(mode, L"reader")) reader();
    else if (is(mode, L"burst300")) burst();
    else if (is(mode, L"stop")) stop(50);
    else if (is(mode, L"smoke")) pairs(2);
    else if (is(mode, L"short")) stop(2);
    else fail(90);
    ExitProcess(0);
}
