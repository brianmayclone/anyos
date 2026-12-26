// SPDX-License-Identifier: MIT
// Sleep at a word in the memory of this process. Needs runtime.h, or
// dispatcher.h in 64-bit code.
#pragma once
#ifdef _M_X64
DISPATCH_IMPORT u32 WxeWaitWord(const volatile u32 *word, u32 expected, u32 ms);
DISPATCH_IMPORT u32 WxeWakeWord(const volatile u32 *word, u32 most);
#endif
// While the word is `expected`, until somebody wakes this thread there. Look
// at the word again afterwards.
static inline void word_wait(const volatile u32 *word, u32 expected, u32 ms) {
#ifdef _M_X64
    WxeWaitWord(word, expected, ms);
#else
    wxe_call(0x331, U(word), expected, ms, 0);
#endif
}
static inline void word_wake(const volatile u32 *word, u32 most) {
#ifdef _M_X64
    WxeWakeWord(word, most);
#else
    wxe_call(0x332, U(word), most, 0, 0);
#endif
}
