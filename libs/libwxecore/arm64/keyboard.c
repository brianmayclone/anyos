// SPDX-License-Identifier: MIT
// Use the shared scan codes and generated anyOS layout tables in User32.
#include "../win32/dispatcher.h"
typedef uint8_t u8;
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
extern int queue_button(int);
#undef WIN
#define WIN(name, bytes)
#include "../win32/keynames32.h"
#define IMPORT DISPATCH_IMPORT
#define EXPORT
#include "../keyboard.h"
