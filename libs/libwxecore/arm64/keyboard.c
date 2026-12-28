// SPDX-License-Identifier: MIT
// Use the generated anyOS layout tables in User32. The scan codes are in
// win32/key_map.c.
#include "../win32/dispatcher.h"
typedef uint8_t u8;
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
#define IMPORT DISPATCH_IMPORT
#define EXPORT
#include "../keyboard.h"
