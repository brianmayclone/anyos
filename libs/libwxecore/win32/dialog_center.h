// SPDX-License-Identifier: MIT
// DS_CENTER: a dialog opens in the middle of the work area. A program may
// measure it there and set another size around the same middle.
#pragma once
#ifdef _M_IX86
extern int __stdcall SystemParametersInfoW(u32, u32, u32 *, u32);
#else
extern int SystemParametersInfoW(u32, u32, u32 *, u32);
#endif
static int dialog_center(u32 style, int width, int height, int *x, int *y) {
    int work[4];
    // A child dialog has its place in the parent.
    if ((style & 0x40000800u) != 0x800u || !SystemParametersInfoW(0x30, 0, (u32 *)work, 0)) return 0;
    *x = work[0] + (work[2] - work[0] - width) / 2;
    *y = work[1] + (work[3] - work[1] - height) / 2;
    if (*x < work[0]) *x = work[0];
    if (*y < work[1]) *y = work[1]; // the title stays in reach
    return 1;
}
