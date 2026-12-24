// SPDX-License-Identifier: MIT
// PE32 file locks and change notifications.
#include "runtime.h"
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
int WIN(LockFile, 20) LockFile(u32 file, u32 low, u32 high, u32 size_low, u32 size_high) {
    return (int)wxe_call8(0x2c6, file, low, high, size_low, size_high, 0, 0, 0);
}
int WIN(UnlockFile, 20) UnlockFile(u32 file, u32 low, u32 high, u32 size_low, u32 size_high) {
    return (int)wxe_call8(0x2c7, file, low, high, size_low, size_high, 0, 0, 0);
}

// Like a network drive that cannot report changes.
u32 WIN(FindFirstChangeNotificationW, 12) FindFirstChangeNotificationW(const u16 *path, int recursive, u32 filter) {
    (void)recursive, (void)filter;
    fail(path ? 1 : 87);
    return UINT32_MAX;
}
u32 WIN(FindFirstChangeNotificationA, 12) FindFirstChangeNotificationA(const char *path, int recursive, u32 filter) {
    return FindFirstChangeNotificationW((const void *)path, recursive, filter);
}
int WIN(FindNextChangeNotification, 4) FindNextChangeNotification(u32 change) { return (void)change, fail(6); }
int WIN(FindCloseChangeNotification, 4) FindCloseChangeNotification(u32 change) { return (void)change, fail(6); }
