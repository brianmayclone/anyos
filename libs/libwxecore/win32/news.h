// SPDX-License-Identifier: MIT
// Sleep until something arrives for this thread, docs/wxe/waiting.md.
// The order matters: take the number, look at everything, then wait with it.
// A sender stores what it has first and tells the receiver afterwards.
#ifdef _M_X64
#ifndef DISPATCH_IMPORT
#define DISPATCH_IMPORT __declspec(dllimport)
#endif
DISPATCH_IMPORT u32 WxeTell(u32 tid);
DISPATCH_IMPORT u32 WxeWaitNews(u32 seen, u32 n, const uintptr_t *handles, u32 ms);
static void news_tell(u32 tid) { WxeTell(tid); }
static u32 news_number(void) { return WxeTell(0); }
static u32 news_wait(u32 seen, u32 n, const uintptr_t *handles, u32 ms) {
    return WxeWaitNews(seen, n, handles, ms);
}
#else
static void news_tell(u32 tid) { wxe_call(0x334, tid, 0, 0, 0); }
static u32 news_number(void) { return wxe_call(0x334, 0, 0, 0, 0); }
static u32 news_wait(u32 seen, u32 n, const uintptr_t *handles, u32 ms) {
    return wxe_call(0x333, seen, n, U(handles), ms);
}
#endif
enum {
    // Everybody who can answer a call tells the caller. This is a net.
    NEWS_ANSWER = 100,
    // Longest sleep of a message loop. A new color scheme, a USB device or a
    // pointer that has left the window do not tell anybody.
    NEWS_LOOP = 10,
    // Handles that are no objects of the kernel, and calls for this thread (APC)
    NEWS_FOREIGN = 1,
};
// Wait for an answer at most until `ms` have passed since `start`.
static void news_answer(u32 seen, u32 start, u32 ms) {
    u32 spent = ms == UINT32_MAX ? 0 : GetTickCount() - start;
    u32 left = ms == UINT32_MAX ? NEWS_ANSWER : spent < ms ? ms - spent : 0;
    if (left) news_wait(seen, 0, NULL, left < NEWS_ANSWER ? left : NEWS_ANSWER);
}
