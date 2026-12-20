// SPDX-License-Identifier: MIT
#include <stdint.h>
#define API __declspec(dllimport)
API void ExitProcess(unsigned);
API uintptr_t FindResourceW(uintptr_t, const uint16_t *, const uint16_t *);
API uintptr_t LoadResource(uintptr_t, uintptr_t);
API unsigned SizeofResource(uintptr_t, uintptr_t);
API const uint16_t *LockResource(uintptr_t);

static uintptr_t lookup(uintptr_t id) {
    return FindResourceW(0, (const uint16_t *)id, (const uint16_t *)10);
}

void mainCRTStartup(void) {
    const unsigned ids[] = {1, 24192, 32767, 32769, 48384};
    for (unsigned i = 0; i < sizeof ids / sizeof *ids; ++i) {
        uintptr_t info = lookup(ids[i]);
        if (!info || SizeofResource(0, info) != 2) ExitProcess(10 + i);
        const uint16_t *p = LockResource(LoadResource(0, info));
        if (!p || *p != ids[i]) ExitProcess(20 + i);
    }
    if (lookup(32768) || lookup(48385)) ExitProcess(30);
    if (!lookup((uintptr_t)L"label")) ExitProcess(31);
    ExitProcess(0);
}
