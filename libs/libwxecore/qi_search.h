// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>

typedef struct {
    const uint32_t *iid;
    int offset;
} ShellInterface;
typedef uint32_t(__stdcall *ShellAddRef)(void *);
static int shell_same_id(const uint32_t *a, const uint32_t *b) {
    return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3];
}

// Both SHLWAPI profiles expose this helper by name and ordinal 219.
#ifdef _WIN64
__declspec(dllexport)
#endif
uint32_t __stdcall QISearch(void *object, const ShellInterface *table, const uint32_t *iid, void **out) {
    static const uint32_t unknown[] = {0, 0, 0xc0, 0x46000000};
    if (!out)
        return 0x80004003;
    *out = NULL;
    if (!object || !table || !iid)
        return 0x80070057;
    int first = shell_same_id(iid, unknown);
    for (; table->iid; ++table) {
        if (first || shell_same_id(iid, table->iid)) {
            void *iface = (uint8_t *)object + table->offset;
            void **vt = *(void ***)iface;
            *out = iface;
            ((ShellAddRef)vt[1])(iface);
            return 0;
        }
    }
    return 0x80004002;
}
