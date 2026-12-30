// SPDX-License-Identifier: MIT
// WinINet on PE32 and PE32+ against winhttp_server.py on the host.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(void) Sleep(U);
API(U) GetLastError(void);
API(U) GetTickCount(void);
API(U) GetCurrentThreadId(void);
API(H) CreateEventW(void *, int, int, const W *);
API(int) SetEvent(H);
API(U) WaitForSingleObject(H, U);
typedef void(__stdcall *Notify)(H, uintptr_t, U, void *, U);
API(H) InternetOpenA(const char *, U, const char *, const char *, U);
API(H) InternetOpenW(const W *, U, const W *, const W *, U);
API(H) InternetConnectA(H, const char *, W, const char *, const char *, U, U, uintptr_t);
API(H) InternetConnectW(H, const W *, W, const W *, const W *, U, U, uintptr_t);
API(H) InternetOpenUrlW(H, const W *, const W *, U, U, uintptr_t);
API(H) HttpOpenRequestA(H, const char *, const char *, const char *, const char *, const char *const *, U, uintptr_t);
API(H) HttpOpenRequestW(H, const W *, const W *, const W *, const W *, const W *const *, U, uintptr_t);
API(int) HttpAddRequestHeadersW(H, const W *, U, U);
API(int) HttpSendRequestA(H, const char *, U, const void *, U);
API(int) HttpSendRequestW(H, const W *, U, const void *, U);
API(int) HttpSendRequestExW(H, void *, void *, U, uintptr_t);
API(int) HttpEndRequestW(H, void *, U, uintptr_t);
API(int) HttpQueryInfoA(H, U, void *, U *, U *);
API(int) HttpQueryInfoW(H, U, void *, U *, U *);
API(int) InternetWriteFile(H, const void *, U, U *);
API(int) InternetReadFile(H, void *, U, U *);
API(int) InternetQueryDataAvailable(H, U *, U, uintptr_t);
API(int) InternetQueryOptionW(H, U, void *, U *);
API(int) InternetSetOptionW(H, U, const void *, U);
API(Notify) InternetSetStatusCallbackW(H, Notify);
API(int) InternetGetCookieExW(const W *, const W *, W *, U *, U, void *);
API(U) InternetSetCookieExW(const W *, const W *, const W *, U, uintptr_t);
API(int) InternetCanonicalizeUrlW(const W *, W *, U *, U);
API(int) FtpDeleteFileW(H, const W *);
API(int) InternetCloseHandle(H);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static H session, connection;
static char text[512];
static W wide[256];
static U status(H r) {
    U code = 0, n = 4;
    return HttpQueryInfoW(r, 0x20000013, &code, &n, 0) ? code : 0;
}
static int same(const W *a, const W *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}
static int body_is(H r, const char *want) {
    for (;;) {
        U n;
        if (!InternetReadFile(r, text, sizeof text, &n)) return 0;
        if (!n) return !*want;
        for (U i = 0; i < n; ++i)
            if (!*want || text[i] != *want++) return 0;
    }
}
static void synchronous(void) {
    U n, value = 5000;
    CHECK(2, InternetSetOptionW(session, 6, &value, 4) && InternetSetOptionW(0, 81, &value, 4));
    // A redirect sets cookies. Only valid ones for that path return.
    H r = HttpOpenRequestW(connection, 0, L"/cookies/set", L"HTTP/1.1", 0, 0, 0x80610800 & ~0x200000u, 0);
    CHECK(3, r && HttpSendRequestW(r, 0, 0, 0, 0) && status(r) == 200 && body_is(r, "sid=1; root=2"));
    n = sizeof wide;
    CHECK(4, InternetQueryOptionW(r, 34, wide, &n) && same(wide, L"http://10.0.2.2:8791/cookies/show"));
    CHECK(5, InternetCloseHandle(r));
    // Script sees no HttpOnly cookie, and a missing one is an error.
    const W *url = L"http://10.0.2.2:8791/cookies/";
    n = 256;
    CHECK(6, InternetGetCookieExW(url, 0, wide, &n, 0, 0) && same(wide, L"root=2") && n == 7);
    n = 0;
    CHECK(7, InternetGetCookieExW(url, 0, 0, &n, 0x2000, 0) && n == 14);
    n = 13;
    CHECK(8, !InternetGetCookieExW(url, 0, wide, &n, 0x2000, 0) && GetLastError() == 122 && n == 14);
    CHECK(9, !InternetGetCookieExW(L"http://example.org/", 0, 0, &n, 0x2000, 0) && GetLastError() == 259);
    CHECK(10, InternetSetCookieExW(url, L"sid", L"9; Path=/cookies", 0, 0) == 5);
    CHECK(11, InternetSetCookieExW(url, 0, L"own=7; path=/; expires=Wed, 09 Jun 2100 10:18:14 GMT", 0x2000, 0) == 1);
    r = HttpOpenRequestA(connection, "GET", "/show", 0, 0, 0, 0, 0);
    CHECK(12, HttpSendRequestA(r, "X-Probe: a", ~0u, 0, 0) && body_is(r, "root=2; own=7") && InternetCloseHandle(r));
    r = HttpOpenRequestA(connection, 0, "show", 0, 0, 0, 0x80000, 0);
    CHECK(13, HttpSendRequestA(r, 0, 0, 0, 0) && body_is(r, "none") && InternetCloseHandle(r));
    // Ending the browser session keeps cookies with an expiry date.
    CHECK(14, InternetSetOptionW(0, 42, 0, 0));
    n = 256;
    CHECK(15, InternetGetCookieExW(url, 0, wide, &n, 0x2000, 0) && same(wide, L"own=7"));

    // Credentials of the connection answer a Basic challenge once.
    H c = InternetConnectW(session, L"10.0.2.2", 8791, L"user", L"pass", 3, 0, 0);
    r = HttpOpenRequestW(c, L"POST", L"/private", 0, 0, 0, 0, 0);
    CHECK(16, HttpSendRequestW(r, 0, 0, "abc", 3) && status(r) == 200 && body_is(r, "open"));
    CHECK(17, InternetCloseHandle(r) && !FtpDeleteFileW(c, L"x") && GetLastError() == 12018 && InternetCloseHandle(c));
    r = HttpOpenRequestW(connection, 0, L"/private", 0, 0, 0, 0, 0);
    // The name of a custom field arrives in the output buffer.
    for (n = 0; (wide[n] = L"www-authenticate"[n]); n++) {}
    U index = 1;
    n = sizeof wide;
    CHECK(18, HttpSendRequestW(r, 0, 0, 0, 0) && status(r) == 401 &&
              HttpQueryInfoW(r, 65535, wide, &n, &index) && wide[0] == 'N' && index == 2);
    n = 4;
    CHECK(19, !HttpQueryInfoA(r, 5 | 0x40000000, text, &n, 0) && InternetCloseHandle(r));

    // A body in pieces with INTERNET_BUFFERS.
    static struct { U size; void *next; const W *header; U length, header_total; void *data; U have, total, low, high; } b;
    b.size = sizeof b;
    b.header = L"X-Probe: b\r\n";
    b.length = 12;
    b.total = 6;
    r = HttpOpenRequestW(connection, L"PUT", L"/echo", 0, 0, 0, 0, 0);
    CHECK(20, HttpSendRequestExW(r, &b, 0, 8, 0) && InternetWriteFile(r, "abc", 3, &n) && n == 3);
    CHECK(21, InternetWriteFile(r, "def", 3, &n) && HttpEndRequestW(r, 0, 0, 0) &&
              body_is(r, "PUT /echo b abcdef") && InternetCloseHandle(r));
    // One read fills the buffer across transfer units.
    static unsigned char large[20000];
    r = InternetOpenUrlW(session, L"http://10.0.2.2:8791/large", 0, 0, 0x84600100, 0);
    CHECK(22, r && InternetReadFile(r, large, sizeof large, &n) && n == sizeof large);
    for (U i = 0; i < n; i++) CHECK(23, large[i] == i % 251);
    CHECK(24, InternetCloseHandle(r));
    n = 256;
    CHECK(25, InternetCanonicalizeUrlW(L"HTTP://Example.org/a b/../c d", wide, &n, 0) &&
              same(wide, L"http://example.org/c%20d"));
}

static struct { H request, done, closed; U thread, result, error, bad, sent, moved, handles; } a;
static void __stdcall notify(H h, uintptr_t context, U event, void *data, U n) {
    if (context != 77) a.bad = 1;
    if (event == 60) {
        a.request = *(H *)data;
        a.handles++;
    } else if (h != a.request)
        a.bad = 2;
    if (event == 31) a.sent++;
    if (event == 110 && n > 20 && ((W *)data)[0] == 'h') a.moved++;
    if (event == 100) {
        if (n != 2 * sizeof(H) || GetCurrentThreadId() == a.thread) a.bad = 3;
        a.result = (U)((H *)data)[0];
        a.error = *(U *)((H *)data + 1);
        SetEvent(a.done);
    }
    if (event == 70) SetEvent(a.closed);
}
// Wait only for calls that announced a completion.
static int settle(int ok) {
    if (ok) return 1;
    if (GetLastError() != 997 || WaitForSingleObject(a.done, 20000)) return 0;
    return a.result != 0;
}
static void asynchronous(void) {
    static unsigned char block[3000];
    U n = 0, total = 0, available = 0;
    a.thread = GetCurrentThreadId();
    a.done = CreateEventW(0, 0, 0, 0);
    a.closed = CreateEventW(0, 0, 0, 0);
    H s = InternetOpenA("WXE", 0, 0, 0, 0x10000000);
    CHECK(40, s && !InternetSetStatusCallbackW(s, notify));
    H c = InternetConnectA(s, "10.0.2.2", 8791, 0, 0, 3, 0, 77);
    H r = HttpOpenRequestA(c, "GET", "/large", 0, 0, 0, 0x84000000, 77);
    CHECK(41, r && a.handles == 2 && a.request == r);
    CHECK(42, !HttpSendRequestA(r, 0, 0, 0, 0) && settle(0) && status(r) == 200 && a.sent == 1);
    CHECK(43, settle(InternetQueryDataAvailable(r, &available, 0, 0)) && available);
    do {
        CHECK(44, settle(InternetReadFile(r, block, sizeof block, &n)));
        for (U i = 0; i < n; i++) CHECK(45, block[i] == (total + i) % 251);
        total += n;
    } while (n);
    CHECK(46, total == 300000 && !a.bad && InternetCloseHandle(r) && !WaitForSingleObject(a.closed, 5000));
    // Without a context the call is synchronous.
    r = HttpOpenRequestA(c, "GET", "/echo", 0, 0, 0, 0, 0);
    CHECK(47, HttpSendRequestA(r, 0, 0, 0, 0) && status(r) == 200 && InternetCloseHandle(r));
    // InternetOpenUrl completes with the request handle.
    a.handles = 0;
    CHECK(48, !InternetOpenUrlW(s, L"http://10.0.2.2:8791/moved", 0, 0, 0, 77) && settle(0));
    CHECK(49, a.result == (U)a.request && a.handles == 1 && a.moved == 2 && status(a.request) == 200);
    CHECK(50, InternetCloseHandle(a.request) && !WaitForSingleObject(a.closed, 5000));
    // Closing cancels, a refused connection reports its error.
    r = HttpOpenRequestA(c, 0, "/slow", 0, 0, 0, 0, 77);
    U start = GetTickCount();
    CHECK(51, !HttpSendRequestA(r, 0, 0, 0, 0) && GetLastError() == 997);
    Sleep(50);
    CHECK(52, GetTickCount() - start < 900 && InternetCloseHandle(r) && !WaitForSingleObject(a.closed, 5000));
    CHECK(53, !WaitForSingleObject(a.done, 0) && !a.result && a.error == 12017);
    CHECK(54, !InternetOpenUrlW(s, L"http://10.0.2.2:9/", 0, 0, 0, 77) && !settle(0) && a.error == 12029);
    CHECK(55, !WaitForSingleObject(a.closed, 5000) && !a.bad); // The failed handle closes itself.
    CHECK(56, InternetCloseHandle(c) && InternetCloseHandle(s));
}
// Exercise HTTP decoding independently of the cookie tests.
enum CodingMode { DEFAULT_RAW, ENABLED, DISABLED, BROKEN, RAW_RESPONSE, MISMATCH, ABSENT };
static U coding_body(H r, const W *path, enum CodingMode mode, int async) {
    U total = 0, n;
    const U size = 32769;
    for (;;) {
        if (mode == ENABLED) {
            U available = ~0u;
            int ready = InternetQueryDataAvailable(r, &available, 0, 0);
            if (async && !total) CHECK(75, !ready);
            CHECK(73, (async ? settle(ready) : ready) &&
                      available <= size - total && (!!available == (total < size)));
        }
        if (!InternetReadFile(r, text, 73, &n)) {
            if (async) {
                CHECK(76, GetLastError() == 997 && !WaitForSingleObject(a.done, 20000));
                if (!a.result) {
                    CHECK(77, mode == BROKEN && a.error == 12175 && !n && total >= 8192);
                    break;
                }
                CHECK(78, !a.error);
            } else {
                CHECK(71, mode == BROKEN && GetLastError() == 12175);
                break;
            }
        }
        CHECK(62, n <= 73);
        if (!n) {
            CHECK(72, mode != BROKEN);
            break;
        }
        if (mode == ENABLED || mode == BROKEN) {
            for (U i = 0; i < n; ++i)
                CHECK(63, (unsigned char)text[i] == (total + i) % 251);
        } else if (!total) {
            CHECK(64, (unsigned char)text[0] == (path[8] == 'g' ? 0x1f : 0x78));
        }
        total += n;
        CHECK(65, total <= size);
    }
    if (mode != BROKEN)
        CHECK(66, mode == ENABLED ? total == size : total && total < size);
    return total;
}
// Reuse one request after EOF. The response headers must describe this
// transfer even when the previous one used the opposite decoding setting.
static void reuse_coding(void) {
    static const W path[] = L"/coding/gzip";
    static const W accept[] = L"Accept-Encoding: gzip\r\n";
    H r = HttpOpenRequestW(connection, L"GET", path, 0, 0, 0, 0, 0);
    CHECK(83, r && HttpAddRequestHeadersW(r, accept, sizeof accept / sizeof *accept - 1, 0x20000000));
    for (U i = 0; i < 3; ++i) {
        U enabled = i != 1, value = ~0u, n = sizeof value;
        CHECK(84, InternetSetOptionW(r, 65, &enabled, sizeof enabled) &&
                  InternetQueryOptionW(r, 65, &value, &n) && n == sizeof value && value == enabled);
        CHECK(85, HttpSendRequestW(r, 0, 0, 0, 0) && status(r) == 200);
        n = sizeof wide;
        if (enabled) {
            CHECK(86, !HttpQueryInfoW(r, 29, wide, &n, 0) && GetLastError() == 12150);
            n = sizeof value;
            CHECK(87, !HttpQueryInfoW(r, 0x20000005, &value, &n, 0) && GetLastError() == 12150);
            coding_body(r, path, ENABLED, 0);
        } else {
            CHECK(88, HttpQueryInfoW(r, 29, wide, &n, 0) && same(wide, L"gzip"));
            n = sizeof value;
            CHECK(89, HttpQueryInfoW(r, 0x20000005, &value, &n, 0) && n == sizeof value);
            CHECK(90, coding_body(r, path, DISABLED, 0) == value);
        }
    }
    CHECK(91, InternetCloseHandle(r));
}
// Close with decoded bytes still buffered and the gzip trailer outstanding.
// A new request on the same connection handle checks the server saw EOF.
static void abandon_coding(void) {
    H r = HttpOpenRequestA(connection, "GET", "/coding/gzip/leave", 0, 0, 0, 0, 0);
    U enabled = 1, n = 0;
    CHECK(92, r && InternetSetOptionW(r, 65, &enabled, sizeof enabled));
    CHECK(93, HttpSendRequestA(r, "Accept-Encoding: gzip\r\n", ~0u, 0, 0) && status(r) == 200);
    CHECK(94, InternetReadFile(r, text, 73, &n) && n == 73);
    for (U i = 0; i < n; ++i) CHECK(95, (unsigned char)text[i] == i);
    CHECK(96, InternetQueryDataAvailable(r, &n, 0, 0) && n && InternetCloseHandle(r));
    r = HttpOpenRequestA(connection, "GET", "/coding/gzip/left", 0, 0, 0, 0, 0);
    CHECK(97, r && HttpSendRequestA(r, 0, 0, 0, 0) && status(r) == 200);
    CHECK(98, body_is(r, "closed") && InternetCloseHandle(r));
}
static void coding_request(const W *path, enum CodingMode mode, int async) {
    H r = HttpOpenRequestW(connection, L"GET", path, 0, 0, 0, 0, async ? 77 : 0);
    U enabled = 1;
    CHECK(60, r);
    if (mode != DEFAULT_RAW && !InternetSetOptionW(r, 65, &enabled, sizeof enabled)) {
        U error = GetLastError(); // INTERNET_OPTION_HTTP_DECODING
        ExitProcess(error ? error : 69);
    }
    if (mode == DISABLED) {
        enabled = 0;
        CHECK(70, InternetSetOptionW(r, 65, &enabled, sizeof enabled));
    }
    static const W accept[] = L"Accept-Encoding: gzip, deflate\r\n";
    static const W other[] = L"Accept-Encoding: deflate\r\n";
    const W *headers = mode == ABSENT ? 0 : mode == MISMATCH ? other : accept;
    U length = 0;
    while (headers && headers[length]) ++length;
    int sent = HttpSendRequestW(r, headers, length, 0, 0);
    if (async) CHECK(74, !sent && settle(0) && !a.error && a.request == r);
    CHECK(61, (async || sent) && status(r) == 200);
    coding_body(r, path, mode, async);
    CHECK(67, InternetCloseHandle(r));
    if (async) CHECK(79, !WaitForSingleObject(a.closed, 5000) && !a.bad);
}
static void coding(const W *path, enum CodingMode mode) {
    coding_request(path, mode, 0);
}
static void async_coding(void) {
    a.thread = GetCurrentThreadId();
    a.done = CreateEventW(0, 0, 0, 0);
    a.closed = CreateEventW(0, 0, 0, 0);
    session = InternetOpenW(L"WXE probe", 1, 0, 0, 0x10000000);
    CHECK(80, a.done && a.closed && session && !InternetSetStatusCallbackW(session, notify));
    connection = InternetConnectW(session, L"10.0.2.2", 8791, 0, 0, 3, 0, 77);
    CHECK(81, connection);
    coding_request(L"/coding/gzip/members", ENABLED, 1);
    coding_request(L"/coding/deflate", ENABLED, 1);
    coding_request(L"/coding/gzip/members/corrupt", BROKEN, 1);
    CHECK(82, a.handles == 4 && InternetCloseHandle(connection) && InternetCloseHandle(session));
}

#ifndef DECODING_ONLY
#define DECODING_ONLY 0
#endif
void start(void) {
    session = InternetOpenW(L"WXE probe", 1, 0, 0, 0);
    connection = InternetConnectW(session, L"10.0.2.2", 8791, 0, 0, 3, 0, 0);
    CHECK(1, session && connection);
    if (DECODING_ONLY) {
        coding(L"/coding/gzip", DEFAULT_RAW);
        coding(L"/coding/deflate", DEFAULT_RAW);
        coding(L"/coding/gzip", ENABLED);
        coding(L"/coding/deflate", ENABLED);
        coding(L"/coding/gzip", DISABLED);
        coding(L"/coding/gzip/no-transform", RAW_RESPONSE);
        coding(L"/coding/gzip/range", RAW_RESPONSE);
        coding(L"/coding/gzip/forced", MISMATCH);
        coding(L"/coding/gzip/forced", ABSENT);
        coding(L"/coding/gzip/truncated", BROKEN);
        coding(L"/coding/gzip/corrupt", BROKEN);
        coding(L"/coding/gzip/members", ENABLED);
        coding(L"/coding/gzip/members/corrupt", BROKEN);
        coding(L"/coding/gzip/members/truncated", BROKEN);
        coding(L"/coding/deflate/members", BROKEN);
        reuse_coding();
        abandon_coding();
        CHECK(68, InternetCloseHandle(connection) && InternetCloseHandle(session));
        async_coding();
        ExitProcess(0);
    }
    synchronous();
    asynchronous();
    ExitProcess(0);
}
