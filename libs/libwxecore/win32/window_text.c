// SPDX-License-Identifier: MIT
// The text of a window. For a window of this program Windows sends WM_SETTEXT,
// WM_GETTEXT or WM_GETTEXTLENGTH, which the window procedure may answer itself.
// DefWindowProc then uses the stored text, never these functions. For a window
// of another program only the stored text counts, so nobody waits for it.
#include "dispatcher.h"
#ifdef _M_IX86
#define API(name, bytes) WIN(name, bytes) name
#define USER(type) type __stdcall
static int native_set_w(uintptr_t h, const void *text) { return wxe_call(0x120, h, U(text), 0, 0); }
static int native_set_a(uintptr_t h, const void *text) { return wxe_call(0x121, h, U(text), 0, 0); }
static int native_get_w(uintptr_t h, void *out, int cap) { return cap > 0 ? (int)wxe_call(0x122, h, U(out), cap, 0) : 0; }
#else
#ifdef _M_ARM64
// ARM64 links these entry points and the message queue into USER32.
// The native text services retain their original NTDLL names.
#define API(name, bytes) __declspec(dllexport) name
#define USER(type) type
#define WxeNativeSetTextW WxeSetWindowTextW
#define WxeNativeSetTextA WxeSetWindowTextA
#define WxeNativeGetTextW WxeGetWindowTextW
#define WxeNativeGetTextA WxeGetWindowTextA
#define WxeNativeTextLengthW WxeGetWindowTextLengthW
#define WxeNativeTextLengthA WxeGetWindowTextLengthA
#else
#define API(name, bytes) __declspec(dllexport) Wxe##name
#define USER(type) DISPATCH_IMPORT type
#endif
USER(int) WxeNativeSetTextW(uintptr_t, const void *);
USER(int) WxeNativeSetTextA(uintptr_t, const void *);
USER(int) WxeNativeGetTextW(uintptr_t, void *, int);
USER(int) WxeNativeGetTextA(uintptr_t, void *, int);
USER(int) WxeNativeTextLengthW(uintptr_t);
USER(int) WxeNativeTextLengthA(uintptr_t);
#define native_set_w WxeNativeSetTextW
#define native_set_a WxeNativeSetTextA
#define native_get_w WxeNativeGetTextW
#endif
USER(u32) GetWindowThreadProcessId(uintptr_t, u32 *);
USER(u32) GetCurrentThreadId(void);
USER(u32) GetCurrentProcessId(void);
USER(uintptr_t) SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
USER(uintptr_t) SendMessageA(uintptr_t, u32, uintptr_t, uintptr_t);

USER(int) IsWindowUnicode(uintptr_t);
USER(int) MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
USER(int) WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
void *malloc(size_t);
void free(void *);

static int ours(uintptr_t h) {
    u32 pid = 0;
    return h && GetWindowThreadProcessId(h, &pid) && pid == GetCurrentProcessId();
}
// True for a window of another thread of this program.
int wxe_elsewhere(uintptr_t h) {
    return ours(h) && GetWindowThreadProcessId(h, NULL) != GetCurrentThreadId();
}

int API(SetWindowTextW, 8)(uintptr_t h, const void *text) {
    if (ours(h) && text && !IsWindowUnicode(h)) {
        // The procedure of this window expects narrow text.
        const int n = WideCharToMultiByte(0, 0, text, -1, NULL, 0, NULL, NULL);
        char *narrow = n > 0 ? malloc((size_t)n) : NULL;
        const int ok = narrow && WideCharToMultiByte(0, 0, text, -1, narrow, n, NULL, NULL) == n &&
                       SendMessageA(h, 0x0c, 0, (uintptr_t)narrow) != 0;
        if (narrow) free(narrow);
        return ok;
    }
    if (ours(h)) return SendMessageW(h, 0x0c, 0, (uintptr_t)text) != 0;
    return native_set_w(h, text);
}
int API(SetWindowTextA, 8)(uintptr_t h, const void *text) {
    if (!ours(h)) return native_set_a(h, text);
    if (!text || !IsWindowUnicode(h)) return SendMessageA(h, 0x0c, 0, (uintptr_t)text) != 0;
    int n = MultiByteToWideChar(0, 0, text, -1, NULL, 0);
    u16 *wide = n > 0 ? malloc((size_t)n * 2) : NULL;
    int ok = wide && MultiByteToWideChar(0, 0, text, -1, wide, n) == n &&
             SendMessageW(h, 0x0c, 0, (uintptr_t)wide) != 0;
    if (wide) free(wide);
    return ok;
}
// The narrow text of a window as wide text of at most `cap` units.
static int widened(uintptr_t h, u16 *out, int cap) {
    enum { BYTES = 4, LONGEST = 1 << 20 }; // of one character in any code page
    const int room = cap < LONGEST ? cap * BYTES : LONGEST * BYTES;
    char *narrow = malloc((size_t)room);
    if (!narrow) return 0;
    *narrow = 0;
    int bytes = (int)SendMessageA(h, 0x0d, (uintptr_t)room, (uintptr_t)narrow);
    if (bytes < 0 || bytes >= room) bytes = 0;
    int n = bytes ? MultiByteToWideChar(0, 0, narrow, bytes, NULL, 0) : 0;
    u16 *wide = n > 0 ? malloc((size_t)n * 2) : NULL;
    n = wide ? MultiByteToWideChar(0, 0, narrow, bytes, wide, n) : 0;
    if (n >= cap) n = cap - 1;
    if (n && (wide[n - 1] & 0xfc00) == 0xd800) --n; // half of a character
    for (int i = 0; i < n; ++i) out[i] = wide[i];
    out[n] = 0;
    if (wide) free(wide);
    free(narrow);
    return n;
}
int API(GetWindowTextW, 12)(uintptr_t h, void *out, int cap) {
    if (out && cap > 0 && ours(h)) {
        *(uint16_t *)out = 0;
        if (!IsWindowUnicode(h)) return widened(h, out, cap);
        return (int)SendMessageW(h, 0x0d, (uintptr_t)cap, (uintptr_t)out);
    }
    return native_get_w(h, out, cap);
}
#if defined(_M_X64) || defined(_M_ARM64)
int API(GetWindowTextA, 12)(uintptr_t h, void *out, int cap) {
    if (!out || cap <= 0 || !ours(h)) return WxeNativeGetTextA(h, out, cap);
    char *text = out;
    *text = 0;
    if (!IsWindowUnicode(h)) return (int)SendMessageA(h, 0x0d, (uintptr_t)cap, (uintptr_t)out);
    // No character needs fewer bytes than units.
    int units = cap;
    u16 *wide = malloc((size_t)units * 2);
    if (!wide) return 0;
    *wide = 0;
    int n = (int)SendMessageW(h, 0x0d, (uintptr_t)units, (uintptr_t)wide);
    if (n < 0 || n >= units) n = 0;
    while (n && WideCharToMultiByte(0, 0, wide, n, NULL, 0, NULL, NULL) >= cap) --n;
    n = n ? WideCharToMultiByte(0, 0, wide, n, text, cap - 1, NULL, NULL) : 0;
    text[n] = 0;
    free(wide);
    return n;
}
int API(GetWindowTextLengthW, 4)(uintptr_t h) {
    return ours(h) ? (int)SendMessageW(h, 0x0e, 0, 0) : WxeNativeTextLengthW(h);
}
int API(GetWindowTextLengthA, 4)(uintptr_t h) {
    return ours(h) ? (int)SendMessageA(h, 0x0e, 0, 0) : WxeNativeTextLengthA(h);
}
#endif
