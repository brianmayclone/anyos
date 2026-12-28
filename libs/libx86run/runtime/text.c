// Printing goes to the host. The only language is C, with letters of 7 bits.
#include "runtime.h"
#include <langinfo.h>
#include <locale.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <wchar.h>

ssize_t write(int file, const void *text, size_t size) {
    if (file != 1 && file != 2) return refuse(EBADF);
    host->log(text, size);
    return size;
}

// The beginning of this type as musl lays it out. Its printing ends here.
struct _IO_FILE {
    unsigned flags;
    unsigned char *rpos, *rend;
    int (*close)(FILE *);
    unsigned char *wend, *wpos, *unused, *wbase;
    size_t (*read)(FILE *, unsigned char *, size_t);
    size_t (*write)(FILE *, const unsigned char *, size_t);
    off_t (*seek)(FILE *, off_t, int);
    unsigned char *buf;
    size_t buf_size;
};

size_t __stdio_write(FILE *f, const unsigned char *text, size_t size) {
    if (f->wpos != f->wbase) host->log((char *)f->wbase, f->wpos - f->wbase);
    if (size) host->log((const char *)text, size);
    f->wend = f->buf + f->buf_size, f->wpos = f->wbase = f->buf;
    return size;
}

size_t __stdout_write(FILE *f, const unsigned char *text, size_t size) {
    return __stdio_write(f, text, size);
}

int __stdio_close(FILE *f) {
    (void)f;
    return 0;
}

int __lockfile(FILE *f) {
    (void)f;
    return 0;
}

void __unlockfile(FILE *f) {
    (void)f;
}

int fputc(int c, FILE *f) {
    unsigned char text = c;
    return fwrite(&text, 1, 1, f) == 1 ? text : EOF;
}

static char language[64];

locale_t newlocale(int mask, const char *name, locale_t old) {
    (void)mask, (void)name, (void)old;
    return (locale_t)language;
}

locale_t uselocale(locale_t now) {
    (void)now;
    return (locale_t)language;
}

void freelocale(locale_t old) {
    (void)old;
}

char *setlocale(int part, const char *name) {
    (void)part, (void)name;
    return "C";
}

char *nl_langinfo_l(nl_item item, locale_t of) {
    (void)item, (void)of;
    return "";
}
ALIAS(char *, __nl_langinfo_l, nl_langinfo_l, nl_item item, locale_t of)

char *nl_langinfo(nl_item item) {
    return nl_langinfo_l(item, uselocale(NULL));
}
ALIAS(char *, __nl_langinfo, nl_langinfo, nl_item item)

const void *__map_file(const char *path, size_t *size) {
    (void)path, (void)size;
    return NULL; // no file with a language
}

size_t __ctype_get_mb_cur_max(void) {
    return 1;
}

size_t mbrtowc(wchar_t *restrict out, const char *restrict text, size_t size, mbstate_t *restrict state) {
    (void)state;
    if (!text) return 0;
    if (!size) return -2;
    if (out) *out = (unsigned char)*text;
    return *text != 0;
}

int mbtowc(wchar_t *restrict out, const char *restrict text, size_t size) {
    return mbrtowc(out, text, size, NULL);
}

size_t wcrtomb(char *restrict out, wchar_t c, mbstate_t *restrict state) {
    (void)state;
    if (out) *out = c < 128 ? c : '?';
    return 1;
}

size_t mbsnrtowcs(wchar_t *restrict out, const char **restrict text, size_t bytes, size_t size, mbstate_t *restrict state) {
    (void)state;
    size_t n = 0;
    for (; n < bytes && (!out || n < size) && (*text)[n]; n++)
        if (out) out[n] = (unsigned char)(*text)[n];
    if (out && n < bytes && n < size) out[n] = 0, *text = NULL; // the end was reached
    else if (out) *text += n;
    return n;
}

size_t mbsrtowcs(wchar_t *restrict out, const char **restrict text, size_t size, mbstate_t *restrict state) {
    return mbsnrtowcs(out, text, SIZE_MAX, size, state);
}

size_t wcsnrtombs(char *restrict out, const wchar_t **restrict text, size_t count, size_t size, mbstate_t *restrict state) {
    size_t n = 0;
    for (; n < count && (!out || n < size) && (*text)[n]; n++)
        if (out) wcrtomb(out + n, (*text)[n], state);
    if (out && n < count && n < size) out[n] = 0, *text = NULL;
    else if (out) *text += n;
    return n;
}

char *strerror(int number) {
    (void)number;
    return "error of the host";
}

int strerror_r(int number, char *out, size_t size) {
    return snprintf(out, size, "error %d", number) < (int)size ? 0 : ERANGE;
}
