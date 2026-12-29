// SPDX-License-Identifier: MIT
// Format of PendingFileRenameOperations, the list of files that Windows moves
// or deletes at the next start of the system. Each entry has two strings: the
// source, and the target or an empty string to delete the source. "!" before
// the target allows replacing. One more empty string ends the list.
#pragma once
#include <stdint.h>

#define PENDING_KEY L"SYSTEM\\CurrentControlSet\\Control\\Session Manager"
#define PENDING_VALUE L"PendingFileRenameOperations"
#define PENDING_LOCK L"Global\\WxePendingMoves"
enum { PENDING_LIMIT = 512 * 1024 }; // bytes of the whole list

// The place after the string at `at`, or 0 if the list ends within it.
static inline uint32_t pending_after(const uint16_t *list, uint32_t units, uint32_t at) {
    while (at < units && list[at]) ++at;
    return at < units ? at + 1 : 0;
}

// The place after the entry at `at`, or 0 at the end of the list. An entry
// without a complete target does not count: it must not turn into another
// order. `*to` is the place of the target.
static inline uint32_t pending_next(const uint16_t *list, uint32_t units, uint32_t at, uint32_t *to) {
    if (at >= units || !list[at]) return 0;
    *to = pending_after(list, units, at);
    return *to ? pending_after(list, units, *to) : 0;
}

// Units of all complete entries, where the next one belongs.
static inline uint32_t pending_length(const uint16_t *list, uint32_t units) {
    uint32_t at = 0, to;
    for (uint32_t next; (next = pending_next(list, units, at, &to)) != 0;) at = next;
    return at;
}

// Whether a name is `\??\C:\` with something after it, the only drive of WXE.
static inline int pending_name(const uint16_t *s) {
    return s[0] == '\\' && s[1] == '?' && s[2] == '?' && s[3] == '\\' && (s[4] | 0x20) == 'c' &&
           s[5] == ':' && s[6] == '\\' && s[7];
}
