// SPDX-License-Identifier: MIT
// PE32+: addresses of hyperlinks: their kind, their moniker, and opening them
// with the browser, the mail program or the program of a document.
#include "hlink.h"
u32 CreateBindCtx(u32, void **);
u32 CreateFileMoniker(const u16 *, void **);
u32 CreateURLMonikerEx(void *, const u16 *, void **, u32);
u32 PathCreateFromUrlW(const u16 *, u16 *, u32 *, u32);
uintptr_t ShellExecuteW(uintptr_t, const u16 *, const u16 *, const u16 *, const u16 *, int);

u16 *link_join(const u16 *a, u16 between, const u16 *b) {
    size_t x = link_length(a), y = link_length(b), at = x;
    u16 *s = malloc((x + y + 2) * sizeof *s);
    if (!s) return NULL;
    __builtin_memcpy(s, a, x * sizeof *s);
    if (between) s[at++] = between;
    if (y) __builtin_memcpy(s + at, b, y * sizeof *s);
    s[at + y] = 0;
    return s;
}
static u16 lower(u16 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
int link_begins(const u16 *text, const char *with) {
    for (; *with; ++with, ++text)
        if (lower(*text) != (u8)*with) return 0;
    return 1;
}
int link_scheme(const u16 *text) {
    int n = 0;
    for (; text[n] && text[n] != ':'; ++n) {
        u16 c = lower(text[n]);
        if (!(c >= 'a' && c <= 'z') && !(n && ((c >= '0' && c <= '9') || c == '+' || c == '-' || c == '.'))) return 0;
    }
    return text[n] && n > 1 ? n : 0; // one letter is a drive
}
u32 link_name(void *moniker, u16 **out) {
    void *context = NULL;
    *out = NULL;
    u32 hr = CreateBindCtx(0, &context);
    if (!hr) hr = METHOD(moniker, MONIKER_NAME, void *, void *, u16 **)(moniker, context, NULL, out);
    link_drop(context);
    return hr;
}
u32 link_moniker(const u16 *text, void **out) {
    enum { PATH = 2084 };
    *out = NULL;
    if (!link_scheme(text)) return CreateFileMoniker(text, out);
    if (!link_begins(text, "file:")) return CreateURLMonikerEx(NULL, text, out, 1); // URL_MK_UNIFORM
    u32 room = PATH;
    u16 *path = malloc(PATH * sizeof *path);
    if (!path) return LINK_OOM;
    u32 hr = PathCreateFromUrlW(text, path, &room, 0);
    if (!link_bad(hr)) hr = CreateFileMoniker(path, out);
    free(path);
    return hr;
}

// A click on a link shows something. It does not start a program that lies
// behind the link.
static int starts_program(const u16 *path) {
    static const char kinds[][6] = {"exe", "com", "bat", "cmd", "scr", "pif", "msi", "msp", "msix", "appx", "reg", "lnk", "url",
                                    "hta", "cpl", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "jar", "dll", "sh", "app"};
    const u16 *end = path + link_length(path), *dot;
    // Windows ignores dots and spaces at the end of a name.
    while (end > path && (end[-1] == '.' || end[-1] == ' ' || end[-1] == '/' || end[-1] == '\\')) --end;
    for (dot = end; dot > path && dot[-1] != '.' && dot[-1] != '\\' && dot[-1] != '/' && dot[-1] != ':'; --dot) {}
    if (dot == path || dot[-1] != '.') return 0;
    if (end - dot > 4) return 0;
    for (unsigned i = 0; i < sizeof kinds / sizeof *kinds; ++i)
        if (link_begins(dot, kinds[i]) && !kinds[i][end - dot]) return 1;
    return 0;
}
u32 link_open(const u16 *address) {
    static const char *const web[] = {"http:", "https:", "ftp:", "mailto:"};
    enum { PATH = 2084 };
    u16 *path = NULL;
    if (link_scheme(address)) {
        int known = 0;
        for (unsigned i = 0; i < sizeof web / sizeof *web; ++i) known |= link_begins(address, web[i]);
        if (!known) {
            if (!link_begins(address, "file:")) return LINK_UNKNOWN_PROTOCOL;
            u32 room = PATH;
            if (!(path = malloc(PATH * sizeof *path))) return LINK_OOM;
            if (link_bad(PathCreateFromUrlW(address, path, &room, 0))) return free(path), LINK_BAD_ARG;
            address = path;
        }
        if (!known && starts_program(address)) return free(path), LINK_DENIED;
    } else if (starts_program(address)) {
        return LINK_DENIED;
    }
    uintptr_t done = ShellExecuteW(0, L"open", address, NULL, NULL, 1);
    free(path);
    if (done > 32) return 0;
    return done ? 0x80070000u | (u32)done : LINK_OOM; // the small numbers are Win32 errors
}
