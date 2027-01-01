// SPDX-License-Identifier: MIT
// cc -std=c11 -Wall -Wextra -Werror tests/compat/windows_uuid_sequence_host.c -o /tmp/uuid-sequence
#include <assert.h>
#include <stdint.h>
#include <string.h>
#define DISPATCH_IMPORT
#define WIN(name, bytes)
typedef uint32_t u32;
enum { INVALID = 87 };
static int64_t clock_ticks;
static unsigned seeds;
static u32 CoCreateGuid(void *out) {
    if (!seeds++) return 1;
    memset(out, 0, 16);
    ((uint8_t *)out)[8] = 0x80;
    return 0;
}
#include "../../libs/libwxecore/win32/uuid_sequence64.h"
void GetSystemTimeAsFileTime(int64_t *value) { *value = clock_ticks; }
int main(void) {
    uint64_t a[2] = {0}, b[2];
    assert(UuidCreateSequential(NULL) == INVALID);
    assert(UuidCreateSequential(a) == 1739 && !a[0] && !a[1]);
    clock_ticks = 116444736000000000LL; // 1970
    assert(UuidCreateSequential(a) == 1824);
    assert(a[0] == 0x11b21dd213814000ULL && a[1] == 0x10080);
    assert(UuidCreateSequential(b) == 1824 && b[0] == a[0] + 1 && b[1] == a[1]);
    clock_ticks = 0;
    assert(UuidCreateSequential(b) == 1824 && b[0] == a[0] + 2 && b[1] == a[1]);
    assert(seeds == 2);
}
