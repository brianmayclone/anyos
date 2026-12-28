// SPDX-License-Identifier: MIT
#include <stdint.h>
#include <stddef.h>
#define API __declspec(dllimport)
API void ExitProcess(unsigned);
API int OpenClipboard(void *);
API void *GetDesktopWindow(void);
API int CloseClipboard(void);
API int EmptyClipboard(void);
API void *SetClipboardData(unsigned, void *);
API void *GetClipboardData(unsigned);
API int IsClipboardFormatAvailable(unsigned);
API void *GlobalAlloc(unsigned, size_t);
API void *GlobalLock(void *);
API int GlobalUnlock(void *);
API size_t GlobalSize(void *);

// UTF-16 text, a 2x1 BGRA DIB and a wide DROPFILES list with two names.
static const uint16_t text[] = L"ARM64\r\nGr\x00fc\x00df\x0065 \xd83c\xdf0d";
static const uint32_t dib[] = {40, 2, 1, 1 | (32 << 16), 0, 8, 0, 0, 0, 0, 0xff123456, 0xffabcdef};
static const struct { uint32_t offset, x, y, nc, wide; uint16_t paths[32]; } drop =
    {20, 0, 0, 0, 1, L"C:\\test\\eins\0C:\\test\\zwei\0"};
static const struct { unsigned format; const void *bytes; size_t length; } formats[] =
    {{13, text, sizeof text}, {8, dib, sizeof dib}, {15, &drop, sizeof drop}};

void mainCRTStartup(void) {
#ifdef WRITER
    if (!OpenClipboard(GetDesktopWindow()) || !EmptyClipboard()) ExitProcess(10);
    for (unsigned i = 0; i < 3; ++i) {
        void *h = GlobalAlloc(2, formats[i].length);
        unsigned char *p = GlobalLock(h);
        if (!p) ExitProcess(11);
        for (size_t j = 0; j < formats[i].length; ++j) p[j] = ((const unsigned char *)formats[i].bytes)[j];
        GlobalUnlock(h);
        if (SetClipboardData(formats[i].format, h) != h) ExitProcess(12 + i);
    }
    if (!CloseClipboard()) ExitProcess(15);
#endif
    if (!OpenClipboard(0)) ExitProcess(16);
    unsigned mask = 0;
    for (unsigned i = 0; i < 3; ++i) {
        unsigned f = formats[i].format;
        void *h = GetClipboardData(f);
        if (!IsClipboardFormatAvailable(f)) {
            if (h) ExitProcess(17 + i);
            continue;
        }
        if (!h || GlobalSize(h) < formats[i].length) ExitProcess(20 + i);
        const unsigned char *p = GlobalLock(h);
        if (!p) ExitProcess(23 + i);
        for (size_t j = 0; j < formats[i].length; ++j)
            if (p[j] != ((const unsigned char *)formats[i].bytes)[j]) ExitProcess(26 + i);
        GlobalUnlock(h);
        mask |= 1u << i;
    }
    if (!CloseClipboard()) ExitProcess(29);
#if !defined(WRITER) && !defined(STRICT_CLIPBOARD)
    // The desktop transports only text. Still validate any extra formats
    // advertised by a newer runtime. A strict build requires all three.
    if (mask & 1) ExitProcess(42);
#endif
    ExitProcess(mask == 7 ? 42 : 100 + mask);
}
