// SPDX-License-Identifier: MIT
// Test both WXE process code pages on Linux and the real USER32 imports in PE32.
#include <stdint.h>
#include <stddef.h>
#ifdef _WIN32
__declspec(dllimport) char *__stdcall CharUpperA(char *);
__declspec(dllimport) char *__stdcall CharLowerA(char *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#else
// The same nls.c and generated Unicode table are used by both guest ABIs.
// Supply only the external Win32 conversion calls through libc iconv.
#include <iconv.h>
#define __stdcall
#define __declspec(...)
#define __pragma(...)
#include "../../libs/libwxecore/win32/nls.c"

#ifdef _M_IX86
u32 GetACP(void) { return 65001; }
#endif

static int transcode(const char *from, const char *to, const char *p, size_t n,
                     char *out, size_t space) {
    iconv_t conv = iconv_open(to, from);
    if (conv == (iconv_t)-1) return 0;
    char *start = out, *in = (char *)p;
    size_t status = iconv(conv, &in, &n, &out, &space);
    iconv_close(conv);
    return status == (size_t)-1 || n ? 0 : (int)(out - start);
}
int MultiByteToWideChar(u32 cp, u32 flags, const char *s, int n, u16 *dst, int cap) {
    if (flags || (cp != 65001 && cp != 1252)) return 0;
    return transcode(cp == 65001 ? "UTF-8" : "CP1252", "UTF-16LE", s, n,
                     (char *)dst, cap * 2) / 2;
}
int WideCharToMultiByte(u32 cp, u32 flags, const u16 *s, int n, char *dst, int cap,
                        const char *fallback, int *used) {
    if (flags || fallback || used || (cp != 65001 && cp != 1252)) return 0;
    return transcode("UTF-16LE", cp == 65001 ? "UTF-8" : "CP1252",
                     (const char *)s, n * 2, dst, cap);
}
#endif

static unsigned check_case(void) {
    if (CharUpperA(NULL) || CharLowerA(NULL)) return 1;
    if ((uintptr_t)CharUpperA((char *)'q') != 'Q' ||
        (uintptr_t)CharLowerA((char *)'U') != 'u' ||
        (uintptr_t)CharLowerA((char *)'7') != '7') return 2;
    char text[] = "aB-42\0z";
    if (CharUpperA(text) != text || text[0] != 'A' || text[1] != 'B' ||
        text[2] != '-' || text[5] || text[6] != 'z') return 3;
    if (CharLowerA(text) != text || text[0] != 'a' || text[1] != 'b' || text[5]) return 4;
#ifdef _M_IX86
    char utf[] = "\xc3\xbc\xf0\x9f\x8c\x8d\xce\xb1\xe2\x82";
    if (CharUpperA(utf) != utf || (uint8_t)utf[1] != 0x9c || (uint8_t)utf[5] != 0x8d ||
        (uint8_t)utf[7] != 0x91 || (uint8_t)utf[8] != 0xe2 ||
        (uint8_t)utf[9] != 0x82 || utf[10]) return 5;
    if (CharLowerA(utf) != utf || (uint8_t)utf[1] != 0xbc || (uint8_t)utf[7] != 0xb1) return 6;
    if ((uintptr_t)CharUpperA((char *)0xbcc3) != 0x9cc3) return 7;
    // Kelvin sign shrinks to k, but U+023A lowercases to the longer
    // U+2C65. No capacity is available beyond the terminating zero.
    char compact[] = "\xe2\x84\xaaX";
    if (CharLowerA(compact) != compact || compact[0] != 'k' ||
        compact[1] != 'x' || compact[2]) return 8;
    char grow[] = "\xc8\xba\0X";
    if (CharLowerA(grow) != grow || (uint8_t)grow[0] != 0xc8 ||
        (uint8_t)grow[1] != 0xba || grow[2] || grow[3] != 'X') return 9;
#else
    char latin[] = "\xfc\xff\x9a\xb5";
    if (CharUpperA(latin) != latin || (uint8_t)latin[0] != 0xdc ||
        (uint8_t)latin[1] != 0x9f || (uint8_t)latin[2] != 0x8a ||
        (uint8_t)latin[3] != 0xb5) return 10;
    if ((uintptr_t)CharLowerA((char *)0xdc) != 0xfc) return 11;
#endif
    return 0;
}
#ifdef _WIN32
void mainCRTStartup(void) { ExitProcess(check_case()); }
#else
int main(void) { return (int)check_case(); }
#endif
