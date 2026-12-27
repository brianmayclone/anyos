// SPDX-License-Identifier: MIT
// PE32+ CRT: stream functions that build on others, and scanning a stream.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
typedef struct Stream Stream;
DISPATCH_IMPORT int *_errno(void);
DISPATCH_IMPORT Stream *__acrt_iob_func(unsigned);
DISPATCH_IMPORT void *realloc(void *, size_t);
DISPATCH_IMPORT void free(void *);
DISPATCH_IMPORT u32 GetModuleFileNameW(uintptr_t, uint16_t *, u32);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const uint16_t *, int, char *, int, const char *, int *);
const char *strerror(int);
int fputs(const char *, Stream *);
int fgetc(Stream *);
int ungetc(int, Stream *);
int ferror(Stream *);
int setvbuf(Stream *, char *, int, size_t);
size_t fread(void *, size_t, size_t, Stream *);
int64_t _ftelli64(Stream *);
int _fseeki64(Stream *, int64_t, int);
void _lock_file(Stream *);
void _unlock_file(Stream *);
uint16_t *_wgetcwd(uint16_t *, int);
// format.c: `reach` hears how far the text was read and whether more of it
// could change the result.
typedef struct { u32 used; int open; } Reach;
int wxe_scan(uint64_t options, const char *text, size_t count, const char *format, void *locale, const uintptr_t *args, Reach *reach);

CRT int getchar(void) { return fgetc(__acrt_iob_func(0)); }
CRT void setbuf(Stream *s, char *buffer) { setvbuf(s, buffer, buffer ? 0 : 4, 512); }
CRT void perror(const char *text) {
    const int code = *_errno();
    Stream *out = __acrt_iob_func(2);
    if (text && *text) fputs(text, out), fputs(": ", out);
    fputs(strerror(code), out);
    fputs("\n", out);
}
static int streams = 512;
CRT int _getmaxstdio(void) { return streams; }
CRT int _setmaxstdio(int count) {
    if (count < 20 || count > 8192) {
        *_errno() = 22;
        return -1;
    }
    return streams = count;
}

CRT char *_getcwd(char *out, int capacity) {
    uint16_t *wide = _wgetcwd(0, 1024);
    if (!wide) return 0;
    const int need = WideCharToMultiByte(0, 0, wide, -1, 0, 0, 0, 0);
    char *text = out;
    if (out ? capacity < need : need <= 0) *_errno() = out && capacity <= 0 ? 22 : 34, text = 0;
    else if (!out && !(text = realloc(0, (size_t)(capacity > need ? capacity : need)))) *_errno() = 12;
    if (text) WideCharToMultiByte(0, 0, wide, -1, text, need, 0, 0);
    free(wide);
    return text;
}

// The path of the program, _wpgmptr.
CRT uint16_t **__p__wpgmptr(void) {
    static uint16_t path[1024], *pointer;
    if (!__atomic_load_n(&pointer, __ATOMIC_ACQUIRE)) {
        GetModuleFileNameW(0, path, 1024);
        __atomic_store_n(&pointer, path, __ATOMIC_RELEASE);
    }
    return &pointer;
}
CRT int _get_wpgmptr(uint16_t **out) {
    if (!out) return *_errno() = 22;
    *out = *__p__wpgmptr();
    return 0;
}

// A file is read ahead and set back behind the last character that was used. A
// pipe or a console gives one character after the other, until the next one
// cannot change the result. That one goes back.
CRT int __stdio_common_vfscanf(uint64_t options, Stream *s, const char *format, void *locale, const uintptr_t *args) {
    enum { LIMIT = 1 << 20 };
    if (!s || !format) {
        *_errno() = 22;
        return -1;
    }
    _lock_file(s);
    const int kept = *_errno();
    const int64_t begin = _ftelli64(s);
    const int seeks = begin >= 0 && !_fseeki64(s, 0, 1);
    *_errno() = kept;
    char *text = 0;
    u32 n = 0, room = 0;
    int result = -1, ended = 0;
    Reach reach = {0, 1};
    while (reach.open && !ended && n < LIMIT) {
        if (n == room) {
            char *more = realloc(text, room = room ? room * 2 : 256);
            if (!more) {
                *_errno() = 12;
                break;
            }
            text = more;
        }
        if (seeks) {
            const u32 got = (u32)fread(text + n, 1, room - n, s);
            ended = got < room - n;
            n += got;
        } else {
            const int c = fgetc(s);
            if (c < 0) ended = 1;
            else text[n++] = (char)c;
        }
        result = wxe_scan(options, text ? text : "", n, format, locale, args, &reach);
    }
    if (ferror(s) && !reach.used) result = -1;
    if (seeks) {
        // Text mode joins CR and LF, so count what lies in the file.
        _fseeki64(s, begin, 0);
        for (u32 left = reach.used; left && fgetc(s) >= 0; --left) {}
    } else if (reach.used < n) ungetc((uint8_t)text[reach.used], s);
    free(text);
    _unlock_file(s);
    return result;
}
