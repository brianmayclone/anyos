// SPDX-License-Identifier: MIT
// Shared WinHTTP entry point test. WinINet uses different scheme IDs.
typedef struct {
    unsigned size;
    uint16_t *scheme;
    unsigned scheme_len, kind;
    uint16_t *host;
    unsigned host_len;
    uint16_t port;
    uint16_t *user;
    unsigned user_len;
    uint16_t *password;
    unsigned password_len;
    uint16_t *path;
    unsigned path_len;
    uint16_t *extra;
    unsigned extra_len;
} WinHttpParts;
__declspec(dllimport) int __stdcall WinHttpCrackUrl(const uint16_t *, unsigned, unsigned, WinHttpParts *);

static void reset_parts(WinHttpParts *p) {
    for (unsigned i = 0; i < sizeof *p; ++i)
        ((volatile unsigned char *)p)[i] = 0;
    p->size = sizeof *p;
}

static int test_crack_url(void) {
    static const uint16_t input[] = L"HTTPS://host:8181/foo?x#1!";
    WinHttpParts p;
    reset_parts(&p);
    p.host_len = p.path_len = p.extra_len = 1;
    if (!WinHttpCrackUrl(input, 25, 0, &p) || p.kind != 2 || p.port != 8181 ||
        p.host != input + 8 || p.host_len != 4 || p.path != input + 17 || p.path_len != 4 ||
        p.extra != input + 21 || p.extra_len != 4)
        return 0;
    uint16_t host[6] = {23,0,0,0,1,42};
    WinHttpParts copy;
    reset_parts(&copy);
    copy.host = host;
    copy.host_len = 4;
    copy.path_len = 1;
    if (WinHttpCrackUrl(L"http://host/a?b", 0, 0, &copy) || GetLastError() != 122 ||
        copy.host_len != 5 || host[0] != 23 || !WinHttpCrackUrl(L"http://host/a?b", 0, 0, &copy) ||
        copy.kind != 1 || copy.port != 80 || copy.host_len != 4 || host[0] != 'h' ||
        host[3] != 't' || host[4] || host[5] != 42 || copy.path_len != 4)
        return 0;
    WinHttpParts empty;
    reset_parts(&empty);
    if (WinHttpCrackUrl(L"https://user@host/", 0, 0x4000, &empty) || GetLastError() != 12005 ||
        WinHttpCrackUrl(L"https://@host/", 0, 0x4000, &empty) || GetLastError() != 12005 ||
        WinHttpCrackUrl(L"ftp://host/", 0, 0, &empty) || GetLastError() != 12006)
        return 0;
    return WinHttpCrackUrl(L"https://host/", 0, 0x4000, &empty) && empty.port == 443;
}
