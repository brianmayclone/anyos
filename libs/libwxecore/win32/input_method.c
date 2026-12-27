// SPDX-License-Identifier: MIT
// No input method editor is installed: contexts exist, compositions do not.
#include "window_table.h"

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
#endif
