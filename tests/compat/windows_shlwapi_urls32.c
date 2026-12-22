// SPDX-License-Identifier: MIT
// Build as a standalone PE32 program or test the same vectors on the host.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t u32;
typedef uint16_t u16;
#ifdef HOST_TEST
#include <stdlib.h>
#define WIN(name, bytes)
#include "../../libs/libwxecore/win32/shlwapi_urls.h"
#else
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(u32);
API int PathIsURLW(const u16 *);
API int UrlIsW(const u16 *, u32);
API const u16 *UrlGetLocationW(const u16 *);
API u32 UrlCreateFromPathW(const u16 *, u16 *, u32 *, u32);
API u32 PathCreateFromUrlW(const u16 *, u16 *, u32 *, u32);
API u32 UrlUnescapeW(u16 *, u16 *, u32 *, u32);
#endif

static u32 length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) { ++a; ++b; }
    return *a == *b;
}

static int test(void) {
    static const struct { const u16 *path, *url; } cases[] = {
        {L"C:\\Games\\One Two\\file.xml", L"file:///C:/Games/One%20Two/file.xml"},
        {L"\\\\host\\share\\file #1.xml", L"file://host/share/file%20%231.xml"},
        {L"Data\\100%.xml", L"file:Data/100%25.xml"},
        {L"\\root\\base", L"file:///root/base"},
        {L"D:\\A&B\\ü.xml", L"file:///D:/A%26B/%FC.xml"}
    };
    static const u16 url[] = L"https://example.org/a#id";
    if (PathIsURLW(NULL) || PathIsURLW(L"") || PathIsURLW(L"D:\\") ||
        PathIsURLW(L"C:data.xml") || PathIsURLW(L"bad path:foo") ||
        !PathIsURLW(L"FILE:///d:/") || !PathIsURLW(url) || !PathIsURLW(L"x-test+v1:a")) return 1;
    if (UrlGetLocationW(url) != url + length(url) - 3 ||
        UrlGetLocationW(L"file:///c:/a#id") || UrlGetLocationW(L"relative#part")) return 2;
    if (!UrlIsW(url, 0) || UrlIsW(L"C:/x", 0) || UrlIsW(url, 3) || !UrlIsW(L"FiLe:///x", 3)) return 3;
    if (!UrlIsW(L"mailto:a@example.org", 1) || UrlIsW(url, 1) || !UrlIsW(L"javascript:0", 2)) return 4;
    if (!UrlIsW(L"file:///a/", 5) || UrlIsW(url, 5) || !UrlIsW(L"www.example.org", 4)) return 5;
    if (!UrlIsW(L"https://host/?x=1", 6) || UrlIsW(L"https://host/#?x", 6) || UrlIsW(NULL, 5)) return 6;
    u16 buf[128];
    for (u32 i = 0; i < sizeof cases / sizeof *cases; ++i) {
        const u16 *file = cases[i].path, *uri = cases[i].url;
        if (PathIsURLW(file) || !PathIsURLW(uri)) return 10 + i;
        u32 n = length(uri);
        buf[n] = 0xabab;
        if (UrlCreateFromPathW(file, buf, &n, 0) != 0x80004003 || n != length(uri)+1 ||
            buf[n-1] != 0xabab) return 20 + i;
        if (UrlCreateFromPathW(file, buf, &n, 0) || n != length(uri) || !same(buf, uri)) return 30 + i;
        n = length(file);
        buf[n] = 0xabab;
        if (PathCreateFromUrlW(uri, buf, &n, 0) != 0x80004003 || n != length(file)+1 ||
            buf[n-1] != 0xabab) return 40 + i;
        if (PathCreateFromUrlW(uri, buf, &n, 0) || n != length(file) || !same(buf, file)) return 50 + i;
    }
    u32 n = 128;
    if (UrlCreateFromPathW(url, buf, &n, 0) != 1 || n != length(url) || !same(buf, url)) return 60;
    if (PathCreateFromUrlW(url, buf, &n, 0) != 0x80070057) return 61;
    if (PathCreateFromUrlW(L"FILE://localhost/C|/a%2fb", buf, &n, 0) ||
        !same(buf, L"C:\\a/b")) return 62;
    if (UrlCreateFromPathW(L"D:\\", buf, &n, 1) != 0x80070057 ||
        PathCreateFromUrlW(L"file:///D:/", buf, &n, 1) != 0x80070057) return 63;
    u16 escaped[] = L"a%2520%7a%Z%?%20#%25";
    n = 1;
    if (UrlUnescapeW(escaped, buf, &n, 0) != 0x80004003 || n != length(L"a%20z%Z%? #%")+1) return 64;
    if (UrlUnescapeW(escaped, buf, &n, 0) || n != length(L"a%20z%Z%? #%") ||
        !same(buf, L"a%20z%Z%? #%")) return 65;
    n = 17;
    if (UrlUnescapeW(escaped, NULL, &n, 0x02100000) || n != 17 ||
        !same(escaped, L"a%20z%Z%?%20#%25")) return 66;
    return 0;
}

#ifdef HOST_TEST
int main(void) { return test(); }
#else
void mainCRTStartup(void) { ExitProcess(test()); }
#endif
