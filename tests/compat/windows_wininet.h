// SPDX-License-Identifier: MIT
// Both PE ABIs use the guest HTTP server. Keep callback handles and
// contexts pointer-sized, including when a callback closes its own handle.
#define INET_IMPORT __declspec(dllimport) __stdcall
typedef void (__stdcall *InetCallback)(uintptr_t, uintptr_t, unsigned, void *, unsigned);
INET_IMPORT InetCallback InternetSetStatusCallbackW(uintptr_t, InetCallback);
INET_IMPORT InetCallback InternetSetStatusCallbackA(uintptr_t, InetCallback);
INET_IMPORT uintptr_t InternetOpenW(const uint16_t *, unsigned, void *, void *, unsigned);
INET_IMPORT uintptr_t InternetOpenUrlW(uintptr_t, const uint16_t *, const uint16_t *, unsigned,
                                       unsigned, uintptr_t);
INET_IMPORT uintptr_t InternetConnectA(uintptr_t, const char *, uint16_t, const char *, const char *,
                                       unsigned, unsigned, uintptr_t);
INET_IMPORT uintptr_t HttpOpenRequestA(uintptr_t, const char *, const char *, const char *, const char *,
                                       const char *const *, unsigned, uintptr_t);
INET_IMPORT int HttpAddRequestHeadersA(uintptr_t, const char *, unsigned, unsigned);
INET_IMPORT int HttpSendRequestW(uintptr_t, const uint16_t *, unsigned, const void *, unsigned);
INET_IMPORT int HttpQueryInfoA(uintptr_t, unsigned, void *, unsigned *, unsigned *);
INET_IMPORT int InternetReadFile(uintptr_t, void *, unsigned, unsigned *);
INET_IMPORT int InternetCloseHandle(uintptr_t);
INET_IMPORT int InternetQueryOptionW(uintptr_t, unsigned, void *, unsigned *);
#undef INET_IMPORT

static unsigned events, cancelled;
static uintptr_t connection_id, request_id;
static const uintptr_t request_ctx = (uintptr_t)0x1234567887654321ull;
static void __stdcall on_internet(uintptr_t h, uintptr_t ctx, unsigned status, void *data, unsigned len) {
    uintptr_t id = data && len == sizeof h ? *(uintptr_t *)data : 0;
    if (events == 0 && ctx == 25 && status == 60 && id)
        connection_id = id;
    else if (events == 1 && ctx == request_ctx && status == 60 && h == connection_id && id)
        request_id = id;
    else if (events == 2 && status == 30 && ctx == request_ctx && h == request_id && !data && !len) {}
    else if (events == 3 && status == 31 && ctx == request_ctx && h == request_id && data && len == 4) {}
    else if (events == 4 && status == 40 && ctx == request_ctx && h == request_id && !data && !len) {}
    else if (events == 5 && status == 41 && ctx == request_ctx && h == request_id &&
             data && len == 4 && *(unsigned *)data) {}
    else if (events == 6 && status == 70 && ctx == request_ctx && h == request_id && h == id) {}
    else {
        events = 100;
        return;
    }
    events++;
}
static void __stdcall cancel_internet(uintptr_t h, uintptr_t ctx, unsigned status, void *data, unsigned len) {
    if (status == 60 && ctx == 27 && len == sizeof h && data && InternetCloseHandle(*(uintptr_t *)data))
        cancelled++;
    else if (status == 70 && ctx == 27 && len == sizeof h && data && h == *(uintptr_t *)data)
        cancelled++;
    else
        cancelled = 100;
}
static int wininet_test(void) {
    unsigned n = 20;
#ifdef _M_IX86
    u32 opts[6] = {1, 0, 0, 2, 7, 0};
    u32 list[] = {20, 0, 2, 0, (u32)opts};
    if (!InternetQueryOptionW(0, 75, list, &n) || opts[1] != 1 || opts[4] != 0 ||
        InternetOpenW(L"test", 3, 0, 0, 0) || GetLastError() != 50)
        return 81;
#endif
    uintptr_t h = InternetOpenW(L"WXE test", 1, 0, 0, 0);
    if (!h || InternetOpenUrlW(h, L"http://user@localhost/", 0, 0, 0, 0) || GetLastError() != 12005 ||
        InternetOpenUrlW(h, L"https://localhost/", 0, 0, 0x1000, 0) || GetLastError() != 50)
        return 92;
    uintptr_t direct = InternetOpenUrlW(h, L"http://127.0.0.1/wxe-test-absent.html#client", 0, 0,
                                         0x84000000, request_ctx);
    unsigned status = 0;
    n = sizeof status;
    if (!direct || !HttpQueryInfoA(direct, 0x20000013, &status, &n, 0) || status != 404 ||
        !InternetCloseHandle(direct))
        return 93;
    if (InternetSetStatusCallbackW(h, on_internet))
        return 87;
    uintptr_t c = InternetConnectA(h, "127.0.0.1", 80, 0, 0, 3, 0, 25);
    if (!c || c != connection_id || InternetSetStatusCallbackA(h, 0) != on_internet)
        return 88;
    const char *accept[] = {"text/html", 0};
    uintptr_t r = HttpOpenRequestA(c, "GET", "/wxe-test-absent.html", 0, 0, accept, 0x84000000, request_ctx);
    unsigned v = 0;
    uintptr_t ctx = 0;
    n = sizeof ctx;
    if (!r || r != request_id || InternetSetStatusCallbackW(c, cancel_internet) != on_internet ||
        !InternetQueryOptionW(r, 45, &ctx, &n) || ctx != request_ctx || n != sizeof ctx)
        return 89;
    if (HttpOpenRequestA(c, "GET", "/", 0, 0, 0, 0, 27) || GetLastError() != 12017 || cancelled != 2 ||
        InternetSetStatusCallbackW(c, 0) != cancel_internet)
        return 90;
    n = 4;
    if (!InternetQueryOptionW(r, 9, &v, &n) || v != 13 ||
        !HttpAddRequestHeadersA(r, "X-Client: WXE", ~0u, 0x20000000) || !HttpSendRequestW(r, 0, 0, 0, 0))
        return 82;
    if (!HttpQueryInfoA(r, 0x20000013, &v, &n, 0) || v != 404)
        return 83;
    char data[256];
    n = 0;
    if (HttpQueryInfoA(r, 1, 0, &n, 0) || GetLastError() != 122 || n < 5 || n > sizeof(data) ||
        !HttpQueryInfoA(r, 1, data, &n, 0) || data[0] != 't' || data[n])
        return 84;
    unsigned total = 0;
    do {
        if (!InternetReadFile(r, data, sizeof data, &n) || (!total && (!n || data[0] != '<')))
            return 85;
        total += n;
    } while (n && total <= 4096);
    if (!total || total > 4096 || !InternetCloseHandle(r) || !InternetCloseHandle(c) ||
        !InternetCloseHandle(h) || InternetCloseHandle(h))
        return 86;
    if (events != 7 || InternetSetStatusCallbackW(r, 0) != (InetCallback)UINTPTR_MAX || GetLastError() != 6)
        return 91;
    return 0;
}
