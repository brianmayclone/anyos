// SPDX-License-Identifier: MIT
// No input method editor is installed: contexts exist, compositions do not.
#include "window_table.h"
#ifdef _M_IX86
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#endif

static int fail(u32 e) {
    SetLastError(e);
    return 0;
}

// The WXE desktop has no active input method contexts. Disabling
// composition is idempotent. Scope a request to this process, the
// calling thread, or a live UI queue in our own process.
int WIN(ImmDisableIME, 4) ImmDisableIME(u32 thread) {
    if (!thread || thread == UINT32_MAX || thread == GetCurrentThreadId())
        return 1;
    wxe_window_lock();
    int found = wxe_queue_slot(thread) != THREADS;
    wxe_window_unlock();
    return found || fail(87);
}

#ifdef _M_IX86
// The current keyboard layout has no composition engine. A thread still
// has a default input context, which a window can detach and reattach.
static u32 thread_imc(u32 tid) { return 0x49000000u | (tid & 0xffffff); }

u32 WIN(ImmGetContext, 4) ImmGetContext(u32 hwnd) {
    wxe_window_lock();
    const int *detached = wxe_window_imc_detached(hwnd);
    u32 h = detached && !*detached ? thread_imc(wxe_window_thread(hwnd)) : 0;
    wxe_window_unlock();
    if (!detached) SetLastError(1400);
    return h;
}

u32 WIN(ImmAssociateContext, 8) ImmAssociateContext(u32 hwnd, u32 h) {
    wxe_window_lock();
    int *detached = wxe_window_imc_detached(hwnd);
    u32 tid = wxe_window_thread(hwnd);
    if (!detached || tid != GetCurrentThreadId() || (h && h != thread_imc(tid))) {
        wxe_window_unlock();
        return fail(detached ? 6 : 1400);
    }
    u32 previous = *detached ? 0 : thread_imc(tid);
    *detached = !h;
    wxe_window_unlock();
    SetLastError(0);
    return previous;
}

typedef struct { u32 context, flags; } Association;

static int associate(u32 hwnd, const Association *a) {
    wxe_window_lock();
    int *detached = wxe_window_imc_detached(hwnd);
    u32 tid = wxe_window_thread(hwnd), error = 0;
    if (!detached) error = 1400;
    else if (tid != GetCurrentThreadId() || (!(a->flags & 0x10) && a->context && a->context != thread_imc(tid))) error = 6;
    else if (!(a->flags & 0x20) || !*detached) *detached = !(a->flags & 0x10) && !a->context;
    wxe_window_unlock();
    return error ? fail(error) : 1;
}
static int __stdcall associate_child(u32 hwnd, intptr_t data) {
    associate(hwnd, (const Association *)data);
    return 1;
}
int WIN(EnumChildWindows, 12) EnumChildWindows(u32, int(__stdcall *)(u32, intptr_t), intptr_t);
// 1 = also the children, 0x10 = back to the default context, 0x20 = leave a
// window alone that has no context.
int WIN(ImmAssociateContextEx, 12) ImmAssociateContextEx(u32 hwnd, u32 h, u32 flags) {
    Association a = {h, flags};
    if (flags & ~0x31u) return fail(87);
    if (!associate(hwnd, &a)) return 0;
    if (flags & 1) EnumChildWindows(hwnd, associate_child, (intptr_t)&a);
    return 1;
}

int WIN(ImmReleaseContext, 8) ImmReleaseContext(u32 hwnd, u32 h) {
    wxe_window_lock();
    u32 tid = wxe_window_thread(hwnd);
    int valid = tid && h == thread_imc(tid);
    wxe_window_unlock();
    return valid;
}

int WIN(ImmGetOpenStatus, 4) ImmGetOpenStatus(u32 h) {
    if (h != thread_imc(GetCurrentThreadId())) SetLastError(6);
    return 0;
}

// Without an input method there is nothing to open.
int WIN(ImmSetOpenStatus, 8) ImmSetOpenStatus(u32 h, int open) {
    if (h != thread_imc(GetCurrentThreadId())) return fail(6);
    return !open;
}

int WIN(ImmGetConversionStatus, 12) ImmGetConversionStatus(u32 h, u32 *conversion, u32 *sentence) {
    if (h != thread_imc(GetCurrentThreadId())) return fail(6);
    if (conversion) *conversion = 0;
    if (sentence) *sentence = 0;
    return 1;
}

u32 WIN(ImmGetDefaultIMEWnd, 4) ImmGetDefaultIMEWnd(u32 hwnd) { return (void)hwnd, 0; }
int WIN(ImmNotifyIME, 16) ImmNotifyIME(u32 h, u32 action, u32 index, u32 value) {
    (void)action; (void)index; (void)value;
    return h == thread_imc(GetCurrentThreadId()) ? 0 : fail(6);
}
int WIN(ImmSetConversionStatus, 12) ImmSetConversionStatus(u32 h, u32 conversion, u32 sentence) {
    if (h != thread_imc(GetCurrentThreadId())) return fail(6);
    return !conversion && !sentence;
}
u32 WIN(ImmGetCompositionStringW, 16) ImmGetCompositionStringW(u32 h, u32 kind, void *out, u32 bytes) {
    (void)h; (void)kind; (void)out; (void)bytes;
    return 0;
}
u32 WIN(ImmGetCompositionStringA, 16) ImmGetCompositionStringA(u32 h, u32 kind, void *out, u32 bytes) {
    return ImmGetCompositionStringW(h, kind, out, bytes);
}
u32 WIN(ImmGetCandidateListW, 16) ImmGetCandidateListW(u32 h, u32 index, void *out, u32 bytes) {
    (void)h; (void)index; (void)out; (void)bytes;
    return 0;
}
u32 WIN(ImmGetCandidateListA, 16) ImmGetCandidateListA(u32 h, u32 index, void *out, u32 bytes) {
    return ImmGetCandidateListW(h, index, out, bytes);
}
u32 WIN(ImmGetIMEFileNameA, 12) ImmGetIMEFileNameA(u32 layout, char *out, u32 cap) {
    (void)layout;
    if (out && cap) *out = 0;
    return 0;
}
u32 WIN(ImmGetVirtualKey, 4) ImmGetVirtualKey(u32 hwnd) { return (void)hwnd, 0xe5; } // VK_PROCESSKEY
int WIN(ImmDisableTextFrameService, 4) ImmDisableTextFrameService(u32 thread) { return (void)thread, 1; }

// Where a program wants its composition, and in which font. Nothing is
// composed, so the context of a thread only keeps them for the program.
typedef struct { u32 style; int place[2], area[4]; } CompositionForm;
typedef struct { u32 index, style; int place[2], area[4]; } CandidateForm;
typedef struct { uint8_t metrics[28]; u16 face[32]; } FontW;
typedef struct { uint8_t metrics[28]; char face[32]; } FontA;
_Static_assert(sizeof(CompositionForm) == 28 && sizeof(CandidateForm) == 32, "forms");
_Static_assert(sizeof(FontW) == 92 && sizeof(FontA) == 60, "LOGFONT");
typedef struct {
    u32 thread; // whose they are; the place of an ended thread is used again
    u32 candidates; // bits of the forms that are set
    int has_composition, has_font;
    CompositionForm composition;
    CandidateForm candidate[4];
    FontW font;
} Wishes;
static Wishes wishes[THREADS];

/// Enters the lock with the wishes of the calling thread, or fails without it.
static Wishes *use(u32 h) {
    const u32 tid = GetCurrentThreadId();
    wxe_window_lock();
    const unsigned slot = wxe_queue_slot(tid);
    if (h != thread_imc(tid) || slot >= THREADS) {
        wxe_window_unlock();
        SetLastError(6);
        return NULL;
    }
    Wishes *w = &wishes[slot];
    if (w->thread != tid) {
        __builtin_memset(w, 0, sizeof *w);
        w->thread = tid;
    }
    return w;
}

int WIN(ImmGetCompositionWindow, 8) ImmGetCompositionWindow(u32 h, CompositionForm *out) {
    if (!out) return fail(87);
    const Wishes *w = use(h);
    if (!w) return 0;
    const int known = w->has_composition;
    const CompositionForm form = w->composition;
    wxe_window_unlock();
    if (known) *out = form;
    return known;
}
int WIN(ImmSetCompositionWindow, 8) ImmSetCompositionWindow(u32 h, const CompositionForm *in) {
    if (!in) return fail(87);
    const CompositionForm form = *in;
    Wishes *w = use(h);
    if (!w) return 0;
    w->composition = form, w->has_composition = 1;
    wxe_window_unlock();
    return 1;
}
int WIN(ImmGetCandidateWindow, 12) ImmGetCandidateWindow(u32 h, u32 index, CandidateForm *out) {
    if (!out || index > 3) return fail(87);
    const Wishes *w = use(h);
    if (!w) return 0;
    const int known = w->candidates >> index & 1;
    const CandidateForm form = w->candidate[index];
    wxe_window_unlock();
    if (known) *out = form;
    return known;
}
int WIN(ImmSetCandidateWindow, 8) ImmSetCandidateWindow(u32 h, const CandidateForm *in) {
    if (!in) return fail(87);
    const CandidateForm form = *in;
    if (form.index > 3) return fail(87);
    Wishes *w = use(h);
    if (!w) return 0;
    w->candidate[form.index] = form, w->candidates |= 1u << form.index;
    wxe_window_unlock();
    return 1;
}
// There is no status window to move.
int WIN(ImmSetStatusWindowPos, 8) ImmSetStatusWindowPos(u32 h, const int *place) {
    if (!place) return fail(87);
    if (!use(h)) return 0;
    wxe_window_unlock();
    return 1;
}

int WIN(ImmGetCompositionFontW, 8) ImmGetCompositionFontW(u32 h, FontW *out) {
    if (!out) return fail(87);
    const Wishes *w = use(h);
    if (!w) return 0;
    const int known = w->has_font;
    const FontW font = w->font;
    wxe_window_unlock();
    if (known) *out = font;
    return known;
}
int WIN(ImmSetCompositionFontW, 8) ImmSetCompositionFontW(u32 h, const FontW *in) {
    if (!in) return fail(87);
    FontW font = *in;
    font.face[31] = 0;
    Wishes *w = use(h);
    if (!w) return 0;
    w->font = font, w->has_font = 1;
    wxe_window_unlock();
    return 1;
}
int WIN(ImmGetCompositionFontA, 8) ImmGetCompositionFontA(u32 h, FontA *out) {
    FontW font;
    if (!out) return fail(87);
    if (!ImmGetCompositionFontW(h, &font)) return 0;
    __builtin_memcpy(out->metrics, font.metrics, sizeof out->metrics);
    if (!WideCharToMultiByte(0, 0, font.face, -1, out->face, 32, NULL, NULL)) out->face[31] = 0;
    return 1;
}
int WIN(ImmSetCompositionFontA, 8) ImmSetCompositionFontA(u32 h, const FontA *in) {
    FontW font = {0};
    char face[33] = {0};
    if (!in) return fail(87);
    __builtin_memcpy(font.metrics, in->metrics, sizeof font.metrics);
    __builtin_memcpy(face, in->face, 32);
    if (!MultiByteToWideChar(0, 0, face, -1, font.face, 32)) font.face[31] = 0;
    return ImmSetCompositionFontW(h, &font);
}

// Setting the text would need an input method.
#define SET_STRING(name) \
    int WIN(name, 24) name(u32 h, u32 index, const void *text, u32 bytes, const void *reading, u32 size) { \
        return (void)h, (void)index, (void)text, (void)bytes, (void)reading, (void)size, 0; \
    }
SET_STRING(ImmSetCompositionStringA)
SET_STRING(ImmSetCompositionStringW)
#endif
