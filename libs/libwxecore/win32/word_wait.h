// SPDX-License-Identifier: MIT
// Sleep at a word in the memory of this process. Needs runtime.h.
#pragma once
// While the word is `expected`, until somebody wakes this thread there. Look
// at the word again afterwards.
static inline void word_wait(const volatile u32 *word, u32 expected, u32 ms) { wxe_call(0x331, U(word), expected, ms, 0); }
static inline void word_wake(const volatile u32 *word, u32 most) { wxe_call(0x332, U(word), most, 0, 0); }
