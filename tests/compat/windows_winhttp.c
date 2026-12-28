// SPDX-License-Identifier: MIT
// WinHTTP on PE32 and PE32+ against winhttp_server.py on the host.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(void) Sleep(U);
API(U) GetLastError(void);
API(void) SetLastError(U);
API(U) GetTickCount(void);
API(U) GetCurrentThreadId(void);
API(H) CreateEventW(void *, int, int, const W *);
API(int) SetEvent(H);
API(U) WaitForSingleObject(H, U);
typedef void(__stdcall *Notify)(H, uintptr_t, U, void *, U);
API(H) WinHttpOpen(const W *, U, const W *, const W *, U);
API(H) WinHttpConnect(H, const W *, W, U);
API(H) WinHttpOpenRequest(H, const W *, const W *, const W *, const W *, const W *const *, U);
API(int) WinHttpAddRequestHeaders(H, const W *, U, U);
API(int) WinHttpSetOption(H, U, const void *, U);
API(int) WinHttpQueryOption(H, U, void *, U *);
API(Notify) WinHttpSetStatusCallback(H, Notify, U, uintptr_t);
API(int) WinHttpSendRequest(H, const W *, U, const void *, U, U, uintptr_t);
API(int) WinHttpWriteData(H, const void *, U, U *);
API(int) WinHttpReceiveResponse(H, void *);
API(int) WinHttpQueryHeaders(H, U, const W *, void *, U *, U *);
API(int) WinHttpQueryDataAvailable(H, U *);
API(int) WinHttpReadData(H, void *, U, U *);
API(int) WinHttpQueryAuthSchemes(H, U *, U *, U *);
API(int) WinHttpSetCredentials(H, U, U, const W *, const W *, void *);
API(int) WinHttpGetProxyForUrl(H, const W *, void *, void *);
API(int) WinHttpCloseHandle(H);
API(int) WinHttpSetTimeouts(H, int, int, int, int);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static H session, connection;
static char text[512];
static H request(const W *verb, const W *path) { return WinHttpOpenRequest(connection, verb, path, 0, 0, 0, 0); }
static U status(H r) {
    U code = 0, n = 4;
    return WinHttpQueryHeaders(r, 0x20000013, 0, &code, &n, 0) ? code : 0;
}
static int body_is(H r, const char *want) {
    U total = 0, n;
    while (WinHttpReadData(r, text + total, 500 - total, &n) && n) total += n;
    for (n = 0; want[n]; n++)
        if (text[n] != want[n]) return 0;
    return n == total;
}
static int wide_is(const W *a, const W *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}
static int go(H r) { return r && WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0) && WinHttpReceiveResponse(r, 0); }

static void synchronous(void) {
    U n, value = 0x10000000, item = 0;
    static W url[128];
    // CONFIGURE_PASSPORT_AUTH: handles opened later inherit it.
    CHECK(2, WinHttpSetOption(session, 83, &value, 4));
    connection = WinHttpConnect(session, L"10.0.2.2", 8791, 0);
    CHECK(1, connection);
    // Success clears the last error.
    SetLastError(2);
    H fresh = request(0, L"/");
    CHECK(27, fresh && !GetLastError());
    SetLastError(2);
    CHECK(28, WinHttpSetOption(fresh, 83, &value, 4) && !GetLastError() && WinHttpCloseHandle(fresh));
    value = 7;
    CHECK(3, !WinHttpSetOption(session, 88, &value, 4) && GetLastError() == 87);
    H r = request(0, L"/moved");
    CHECK(4, go(r) && status(r) == 200 && body_is(r, "GET /dir/other - "));
    n = sizeof url;
    CHECK(5, WinHttpQueryOption(r, 34, url, &n) && wide_is(url, L"http://10.0.2.2:8791/dir/other"));
    // Several fields of one name, the raw block and a date.
    static W field[64];
    static U zeros[4];
    W *time = (W *)zeros;
    n = sizeof field;
    CHECK(6, WinHttpQueryHeaders(r, 43, 0, field, &n, &item) && wide_is(field, L"a=1") && item == 1 && n == 6);
    n = sizeof field;
    CHECK(7, WinHttpQueryHeaders(r, 43, 0, field, &n, &item) && wide_is(field, L"b=2") && item == 2);
    n = sizeof field;
    CHECK(8, !WinHttpQueryHeaders(r, 43, 0, field, &n, &item) && GetLastError() == 12150);
    n = 0;
    CHECK(9, !WinHttpQueryHeaders(r, 21, 0, 0, &n, 0) && GetLastError() == 122 && n > 60);
    n = 16;
    CHECK(10, WinHttpQueryHeaders(r, 0x40000009, 0, time, &n, 0) && time[0] >= 2026 && time[1] - 1u < 12);
    CHECK(11, WinHttpCloseHandle(r));

    r = request(L"GET", L"/moved");
    value = 0;
    CHECK(12, WinHttpSetOption(r, 88, &value, 4) && go(r) && status(r) == 302 && WinHttpCloseHandle(r));
    r = request(0, L"/loop");
    CHECK(13, !go(r) && GetLastError() == 12156 && WinHttpCloseHandle(r));
    r = request(0, L"/passport");
    CHECK(14, go(r) && status(r) == 401 && WinHttpCloseHandle(r));

    // A repeated body, header changes, and a body sent in pieces.
    r = request(L"POST", L"/repeat");
    CHECK(15, WinHttpAddRequestHeaders(r, L"X-Probe: one\r\nX-Other: 1", ~0u, 0x20000000));
    CHECK(16, !WinHttpAddRequestHeaders(r, L"X-Probe: two", ~0u, 0x10000000) && GetLastError() == 12155);
    CHECK(17, WinHttpAddRequestHeaders(r, L"X-Probe: two", ~0u, 0x80000000));
    CHECK(18, WinHttpSendRequest(r, 0, 0, "abc", 3, 3, 0) && WinHttpReceiveResponse(r, 0) &&
              body_is(r, "POST /echo two abc") && WinHttpCloseHandle(r));
    r = request(L"PUT", L"echo");
    CHECK(19, WinHttpSendRequest(r, 0, 0, "ab", 2, 6, 0) && !WinHttpReceiveResponse(r, 0) && GetLastError() == 12019);
    CHECK(20, WinHttpWriteData(r, "cd", 2, &n) && n == 2 && WinHttpWriteData(r, "ef", 2, &n) &&
              WinHttpReceiveResponse(r, 0) && body_is(r, "PUT /echo - abcdef") && WinHttpCloseHandle(r));
    r = request(L"PUT", L"/echo");
    CHECK(21, WinHttpSendRequest(r, L"Content-Length: 3", ~0u, 0, 0, 0, 0) && WinHttpWriteData(r, "xyz", 3, &n) &&
              WinHttpReceiveResponse(r, 0) && body_is(r, "PUT /echo - xyz") && WinHttpCloseHandle(r));

    // The same request again with credentials.
    U all = 0, first = 0, target = 0;
    r = request(0, L"/private");
    CHECK(22, go(r) && status(r) == 401 && WinHttpQueryAuthSchemes(r, &all, &first, &target));
    CHECK(23, all == (8 | 16 | 1) && first == 8 && !target);
    CHECK(24, !WinHttpSetCredentials(r, 0, 2, L"user", L"pass", 0) && GetLastError() == 50);
    CHECK(25, WinHttpSetCredentials(r, 0, 1, L"user", L"pass", 0) && go(r) && status(r) == 200 &&
              body_is(r, "open") && WinHttpCloseHandle(r));

    struct { U flags, detect; const W *url; void *reserved; U more; int logon; } options = {1, 3, 0, 0, 0, 0};
    // The limit counts while nothing arrives and not for the whole transfer.
    r = request(0, L"/drip");
    CHECK(29, WinHttpSetTimeouts(r, 0, 10000, 3000, 3000));
    CHECK(30, go(r) && body_is(r, "012345") && WinHttpCloseHandle(r));
    r = request(0, L"/stall");
    U began = GetTickCount();
    CHECK(31, WinHttpSetTimeouts(r, 0, 10000, 3000, 3000) && go(r) && WinHttpReadData(r, text, 1, &n) && n == 1 && !WinHttpReadData(r, text, 1, &n) &&
              GetLastError() == 12002 && GetTickCount() - began < 10000 && WinHttpCloseHandle(r));
    // One connection takes several requests, also after a failed one.
    static char port[8];
    CHECK(32, (r = request(0, L"/peer")) && go(r) && WinHttpReadData(r, port, 7, &n) && n > 3 && body_is(r, "") &&
              WinHttpCloseHandle(r));
    r = request(0, L"/peer");
    CHECK(33, go(r) && body_is(r, port) && WinHttpCloseHandle(r));
    r = request(L"POST", L"/hangup");
    CHECK(34, WinHttpSendRequest(r, 0, 0, "abc", 3, 3, 0) && WinHttpReceiveResponse(r, 0) && !body_is(r, port) &&
              WinHttpCloseHandle(r));
    r = request(0, L"/hangup");
    CHECK(35, go(r) && WinHttpReadData(r, text, 7, &n) && n > 3 && body_is(r, "") && WinHttpCloseHandle(r));
    Sleep(200);
    r = request(0, L"/echo");
    CHECK(36, go(r) && body_is(r, "GET /echo - ") && WinHttpCloseHandle(r));
    // Giving up ends the connection although the server is silent.
    r = request(0, L"/leave");
    CHECK(37, WinHttpSetTimeouts(r, 0, 10000, 0, 0));
    CHECK(38, go(r) && WinHttpReadData(r, text, 1, &n) && n == 1 && WinHttpCloseHandle(r));
    Sleep(5000);
    r = request(0, L"/left");
    CHECK(39, go(r) && body_is(r, "yes") && WinHttpCloseHandle(r));
    void *proxy[3];
    CHECK(26, !WinHttpGetProxyForUrl(session, L"http://example.com/", &options, proxy) && GetLastError() == 12180);
}

static struct { H request, done, closed; U thread, sent, received, total, failed, error, bad, creates; } a;
static unsigned char block[5000];
static void __stdcall notify(H h, uintptr_t context, U event, void *data, U n) {
    if (event == 0x400) {
        a.creates++;
        return;
    }
    if (context != 77 || h != a.request) a.bad = event;
    if (event == 0x800) SetEvent(a.closed);
    if (!(event & 0x7e0000)) return;
    if (GetCurrentThreadId() == a.thread) a.bad = 1;
    if (event == 0x400000) {
        a.sent++;
        if (!WinHttpReceiveResponse(h, 0)) a.bad = 2;
    } else if (event == 0x20000) {
        a.received++;
        if (!WinHttpQueryDataAvailable(h, 0)) a.bad = 3;
    } else if (event == 0x40000) {
        U count = *(U *)data;
        if (n != 4) a.bad = 4;
        if (!count) SetEvent(a.done);
        else if (!WinHttpReadData(h, block, count < sizeof block ? count : sizeof block, 0)) a.bad = 5;
    } else if (event == 0x80000) {
        if (data != block) a.bad = 6;
        for (U i = 0; i < n; i++)
            if (block[i] != (a.total + i) % 251) a.bad = 7;
        a.total += n;
        if (!WinHttpQueryDataAvailable(h, 0)) a.bad = 8;
    } else if (event == 0x200000) {
        a.failed = (U)((uintptr_t *)data)[0];
        a.error = *(U *)((uintptr_t *)data + 1);
        SetEvent(a.done);
    }
}
static void asynchronous(void) {
    a.thread = GetCurrentThreadId();
    a.done = CreateEventW(0, 0, 0, 0);
    a.closed = CreateEventW(0, 0, 0, 0);
    H s = WinHttpOpen(L"WXE", 1, 0, 0, 0x10000000);
    CHECK(40, s && !WinHttpSetStatusCallback(s, notify, 0xffffffff, 0));
    H c = WinHttpConnect(s, L"10.0.2.2", 8791, 0);
    a.request = WinHttpOpenRequest(c, 0, L"/large", 0, 0, 0, 0);
    CHECK(41, a.request && a.creates == 2 && WinHttpSendRequest(a.request, 0, 0, 0, 0, 0, 77));
    CHECK(42, !WaitForSingleObject(a.done, 20000));
    CHECK(43, !a.bad && !a.failed && a.sent == 1 && a.received == 1 && a.total == 300000);
    CHECK(44, WinHttpCloseHandle(a.request) && !WaitForSingleObject(a.closed, 5000));
    // Calls return at once. Closing cancels the operation in progress.
    a.request = WinHttpOpenRequest(c, 0, L"/slow", 0, 0, 0, 0);
    U start = GetTickCount();
    CHECK(45, WinHttpSendRequest(a.request, 0, 0, 0, 0, 0, 77));
    while (a.sent < 2) Sleep(1);
    Sleep(50);
    CHECK(46, !WinHttpSendRequest(a.request, 0, 0, 0, 0, 0, 77) && GetLastError() == 12019);
    CHECK(47, GetTickCount() - start < 900 && a.received == 1 && WinHttpCloseHandle(a.request));
    CHECK(48, !WaitForSingleObject(a.closed, 5000) && a.failed == 1 && a.error == 12017 && !a.bad);
    // A refused connection arrives as REQUEST_ERROR.
    WaitForSingleObject(a.done, 0);
    H other = WinHttpConnect(s, L"10.0.2.2", 9, 0);
    a.request = WinHttpOpenRequest(other, 0, 0, 0, 0, 0, 0);
    a.sent = 0;
    CHECK(49, WinHttpSendRequest(a.request, 0, 0, 0, 0, 0, 77) && !WaitForSingleObject(a.done, 30000));
    CHECK(50, a.failed == 1 && a.error == 12029 && !a.bad);
    CHECK(51, WinHttpCloseHandle(a.request) && !WaitForSingleObject(a.closed, 5000));
    CHECK(52, WinHttpCloseHandle(other) && WinHttpCloseHandle(c) && WinHttpCloseHandle(s));
}
void start(void) {
    session = WinHttpOpen(L"WXE probe", 1, 0, 0, 0);
    CHECK(1, session);
    synchronous();
    asynchronous();
    ExitProcess(0);
}
