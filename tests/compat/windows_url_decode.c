// SPDX-License-Identifier: MIT
// InternetCrackUrl and WinHttpCrackUrl with ICU_DECODE and ICU_ESCAPE, a request
// for such a path and a header that is joined to none. Installers of the WiX
// Toolset fetch their packages this way. Needs winhttp_server.py on the host.
// Exit code 0, or the number of the failed step.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API(t) __declspec(dllimport) t __stdcall
typedef struct {
    U size; W *scheme; U scheme_len, kind; W *host; U host_len; uint16_t port; W *user; U user_len;
    W *password; U password_len; W *path; U path_len; W *extra; U extra_len;
} Parts;
API(__declspec(noreturn) void) ExitProcess(U);
API(U) GetLastError(void);
API(int) InternetCrackUrlW(const W *, U, U, Parts *);
API(int) InternetCrackUrlA(const char *, U, U, Parts *);
API(int) WinHttpCrackUrl(const W *, U, U, Parts *);
API(H) InternetOpenW(const W *, U, const W *, const W *, U);
API(H) InternetConnectW(H, const W *, uint16_t, const W *, const W *, U, U, uintptr_t);
API(H) HttpOpenRequestW(H, const W *, const W *, const W *, const W *, const W *const *, U, uintptr_t);
API(int) HttpAddRequestHeadersW(H, const W *, U, U);
API(int) HttpSendRequestW(H, const W *, U, const void *, U);
API(int) InternetReadFile(H, void *, U, U *);
enum { DECODE = 0x10000000, COMMA = 0x40000000 };
static const U ESCAPE = 0x80000000u, REPLACE = 0x80000000u;
static W host[64], user[64], path[64], extra[64];
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static Parts parts(U room) {
    Parts p = {.size = sizeof p, .host = host, .host_len = 64, .user = user, .user_len = 64,
               .path = path, .path_len = room, .extra = extra, .extra_len = 64};
    return p;
}
void mainCRTStartup(void) {
    static const W url[] = L"https://a%20b@host/x%20y%2fz%zz%00%4?q=%41#%e4";
    Parts p = parts(64);
    // Both flags as an installer passes them
    CHECK(1, InternetCrackUrlW(url, 0, DECODE | ESCAPE, &p) && p.kind == 4 && p.port == 443);
    CHECK(2, same(host, L"host") && same(user, L"a b") && p.user_len == 3);
    CHECK(3, same(path, L"/x y/z%zz%00%4") && p.path_len == 14);
    CHECK(4, same(extra, L"?q=A#\xe4") && p.extra_len == 6);
    // The room is counted after decoding.
    p = parts(14);
    CHECK(5, !InternetCrackUrlW(url, 0, DECODE, &p) && GetLastError() == 122 && p.path_len == 15);
    CHECK(6, InternetCrackUrlW(url, 0, DECODE, &(Parts){.size = sizeof p, .path = path, .path_len = 15, .extra = extra, .extra_len = 64}));
    // A pointer into the input cannot be decoded.
    p = (Parts){.size = sizeof p, .path_len = 1};
    CHECK(7, !InternetCrackUrlW(url, 0, DECODE, &p) && GetLastError() == 87 && !p.path);
    // Without the flags everything stays.
    p = parts(64);
    CHECK(8, InternetCrackUrlW(url, 0, 0, &p) && same(path, L"/x%20y%2fz%zz%00%4") && same(user, L"a%20b"));
    p = parts(64);
    CHECK(9, InternetCrackUrlA("http://host/a%20b", 0, DECODE, &p) && p.path_len == 4);
    const char *narrow = (const char *)path;
    CHECK(10, narrow[2] == ' ' && narrow[3] == 'b' && !narrow[4]);
    // WinHTTP: decoding, and escaping as the opposite
    p = parts(64);
    CHECK(11, WinHttpCrackUrl(url, 0, DECODE, &p) && p.kind == 2 && same(path, L"/x y/z%zz%00%4"));
    p = parts(64);
    CHECK(12, WinHttpCrackUrl(L"http://host/a b\xe4%20{", 0, ESCAPE, &p) && same(path, L"/a%20b%C3%A4%20%7B"));
    // The decoded path goes out as one target.
    static char answer[64];
    static const char want[] = "GET /large%20one one ";
    U n = 0;
    H session = InternetOpenW(L"test", 0, 0, 0, 0);
    H connection = InternetConnectW(session, L"10.0.2.2", 8791, 0, 0, 3, 0, 0);
    H request = HttpOpenRequestW(connection, L"GET", L"/large one", 0, 0, 0, 0, 0);
    CHECK(20, request);
    // Joining begins a header, replacing needs one.
    CHECK(21, !HttpAddRequestHeadersW(request, L"X-Probe: none", ~0u, REPLACE) && GetLastError() == 12150);
    CHECK(22, HttpAddRequestHeadersW(request, L"X-Probe: one", ~0u, COMMA));
    CHECK(23, HttpSendRequestW(request, 0, 0, 0, 0));
    CHECK(24, InternetReadFile(request, answer, sizeof answer, &n) && n >= sizeof want - 1);
    for (U i = 0; i < sizeof want - 1; ++i) CHECK(25, answer[i] == want[i]);
    ExitProcess(0);
}
