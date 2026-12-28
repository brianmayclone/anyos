// SPDX-License-Identifier: MIT
// Compares lists of shell items. The names of files count without their case.
#include "dispatcher.h"
typedef uint8_t u8;
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
int API CompareStringOrdinal(const u16 *, int, const u16 *, int, int);
enum { TAG = 0x5857 }; // see shell_items.h

static u32 bytes(const u8 *item) { return item[0] | (u32)item[1] << 8; }
static int own(const u8 *item, u32 n) { return n > 4 && !(n & 1) && (item[2] | (u32)item[3] << 8) == TAG; }
static int same(const u8 *a, const u8 *b, u32 n) {
    if (bytes(b) != n) return 0;
    if (!own(a, n) || !own(b, n)) return !__builtin_memcmp(a, b, n);
    // Records in front of these may have an odd size.
    u16 x[260], y[260];
    if (n - 4 > sizeof x) return 0;
    __builtin_memcpy(x, a + 4, n - 4), __builtin_memcpy(y, b + 4, n - 4);
    return CompareStringOrdinal(x, (int)(n - 4) / 2, y, (int)(n - 4) / 2, 1) == 2;
}
// What follows PARENT in CHILD, NULL if it does not begin with it.
static const u8 *rest(const u8 *parent, const u8 *child) {
    u32 n;
    if (!parent || !child) return NULL;
    for (; (n = bytes(parent)); parent += n, child += n)
        if (n < 2 || !same(parent, child, n)) return NULL;
    return child;
}
WIN(ILFindChild, 8) u8 *ILFindChild(const u8 *parent, const u8 *child) { return (u8 *)rest(parent, child); }
int WIN(ILIsEqual, 8) ILIsEqual(const u8 *a, const u8 *b) {
    if (a == b) return 1;
    const u8 *left = rest(a, b);
    return left && !bytes(left);
}
int WIN(ILIsParent, 12) ILIsParent(const u8 *parent, const u8 *child, int immediate) {
    const u8 *left = rest(parent, child);
    if (!left || !immediate) return left != NULL;
    u32 n = bytes(left);
    return n >= 2 && !bytes(left + n);
}
// anyOS has no policies that take functions of the shell away.
u32 WIN(SHRestricted, 4) SHRestricted(u32 policy) { return (void)policy, 0; }
