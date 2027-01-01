// SPDX-License-Identifier: MIT
// Text of the clipboard: exchange with anyOS and conversion between
// CF_TEXT, CF_OEMTEXT and CF_UNICODETEXT. Included by clipboard64.h.
#pragma once
enum { CF_ANSI = 1, CF_OEM = 7, CF_UNICODE = 13 };
enum { CLIP_READ, CLIP_WRITE, CLIP_READ_FILES, CLIP_WRITE_FILES, CLIP_FILE_UNITS = 65536, CLIP_UNITS = 1024 * 1024 };
#ifdef _M_IX86
static u32 WxeClipboardText(u32 write, void *text, u32 units) {
    return wxe_call(0x18c, write, (u32)text, units, 0);
}
void *__stdcall GlobalAlloc(u32, size_t);
void *__stdcall GlobalLock(void *);
int __stdcall GlobalUnlock(void *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#else
DISPATCH_IMPORT u32 WxeClipboardText(u32, void *, u32);
void *GlobalAlloc(u32, size_t);
void *GlobalLock(void *);
int GlobalUnlock(void *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#endif

// A contended transfer must neither cache an empty clipboard nor lose
// a pending write. Record the status before freeing any scratch buffers.
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
static u32 clipboard_transfer(u32 op, void *data, u32 count, int *busy) {
    u32 saved = GetLastError();
    SetLastError(0);
    u32 result = WxeClipboardText(op, data, count);
    *busy = !result && GetLastError() == 170;
    if (result || !GetLastError()) SetLastError(saved);
    return result;
}

static int text_format(u32 format) {
    return format == CF_ANSI || format == CF_OEM || format == CF_UNICODE;
}

// Windows separates lines with CR LF, anyOS with LF.
static void *with_carriage_returns(const u16 *text, u32 units) {
    u32 size = units + 1;
    for (u32 i = 0; i < units; ++i) size += text[i] == '\n' && (!i || text[i - 1] != '\r');
    void *h = GlobalAlloc(2, size * sizeof(u16)); // GMEM_MOVEABLE
    u16 *out = h ? GlobalLock(h) : NULL;
    if (!out) return NULL;
    for (u32 i = 0; i < units; ++i) {
        if (text[i] == '\n' && (!i || text[i - 1] != '\r')) *out++ = '\r';
        *out++ = text[i];
    }
    *out = 0;
    GlobalUnlock(h);
    return h;
}

// The text that anyOS has, as CF_UNICODETEXT, or NULL.
static void *desktop_text(int *busy) {
    u16 *buffer = GlobalAlloc(0, CLIP_UNITS * sizeof(u16));
    if (!buffer) return NULL;
    u32 units = clipboard_transfer(CLIP_READ, buffer, CLIP_UNITS, busy);
    void *h = units && units <= CLIP_UNITS ? with_carriage_returns(buffer, units) : NULL;
    GlobalFree(buffer);
    return h;
}

// Hands CF_UNICODETEXT to anyOS. Returns its new sequence number or 0.
static u32 publish_text(void *h, int *busy) {
    size_t cap = GlobalSize(h) / sizeof(u16);
    const u16 *text = GlobalLock(h);
    if (!text) return 0;
    size_t room = cap < CLIP_UNITS ? cap : CLIP_UNITS;
    u16 *buffer = GlobalAlloc(0, room * sizeof(u16));
    u32 units = 0, sequence = 0;
    size_t i = 0;
    for (; buffer && i < cap && text[i] && units < CLIP_UNITS; ++i)
        if (text[i] != '\r' || i + 1 >= cap || text[i + 1] != '\n') buffer[units++] = text[i];
    // Part of a text would be worse than none.
    if (units && (i == cap || !text[i])) sequence = clipboard_transfer(CLIP_WRITE, buffer, units, busy);
    GlobalUnlock(h);
    if (buffer) GlobalFree(buffer);
    return sequence;
}

// A copy of the text in another text format, or NULL.
static void *convert_text(void *h, u32 from, u32 to) {
    size_t size = GlobalSize(h);
    const void *text = GlobalLock(h);
    if (!text) return NULL;
    void *out = NULL;
    if (from == CF_UNICODE) {
        const u16 *wide = text;
        int n = 0;
        while ((size_t)n < size / sizeof(u16) && wide[n]) ++n;
        int bytes = n ? WideCharToMultiByte(to == CF_OEM, 0, wide, n, NULL, 0, NULL, NULL) : 0;
        char *to_text = (out = GlobalAlloc(2, bytes + 1)) ? GlobalLock(out) : NULL;
        if (to_text) {
            if (n) WideCharToMultiByte(to == CF_OEM, 0, wide, n, to_text, bytes, NULL, NULL);
            to_text[bytes] = 0;
            GlobalUnlock(out);
        }
    } else {
        const char *narrow = text;
        int n = 0;
        while ((size_t)n < size && narrow[n]) ++n;
        int units = n ? MultiByteToWideChar(from == CF_OEM, 0, narrow, n, NULL, 0) : 0;
        u16 *to_text = (out = GlobalAlloc(2, (units + 1) * sizeof(u16))) ? GlobalLock(out) : NULL;
        if (to_text) {
            if (n) MultiByteToWideChar(from == CF_OEM, 0, narrow, n, to_text, units);
            to_text[units] = 0;
            GlobalUnlock(out);
        }
    }
    GlobalUnlock(h);
    return out;
}
