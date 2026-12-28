// SPDX-License-Identifier: MIT
// PE32+: the switches of the browser control. WXE has none that they would
// change, so a program gets back what it set.
#include "calls64.h"
enum { FEATURES = 28, ON_THREAD = 1, ON_PROCESS = 2, INVALID = 0x80070057u, NOT_DONE = 0x80004001u };
static u32 enabled;
EXPORT u32 CoInternetIsFeatureEnabled(u32 feature, u32 flags) {
    if (feature >= FEATURES) return INVALID;
    return (flags & ON_PROCESS) && (__atomic_load_n(&enabled, __ATOMIC_RELAXED) >> feature & 1) ? 0 : 1; // S_FALSE is off
}
EXPORT u32 CoInternetSetFeatureEnabled(u32 feature, u32 flags, int on) {
    if (feature >= FEATURES || !flags) return INVALID;
    if (flags != ON_PROCESS) return NOT_DONE;
    if (on) __atomic_or_fetch(&enabled, 1u << feature, __ATOMIC_RELAXED);
    else __atomic_and_fetch(&enabled, ~(1u << feature), __ATOMIC_RELAXED);
    return 0;
}
EXPORT u32 RegisterMediaTypeClass(void *context, u32 count, const char *const *types, const void *classes, u32 reserved) {
    return (void)count, !context || !types || !classes || reserved ? INVALID : NOT_DONE;
}
