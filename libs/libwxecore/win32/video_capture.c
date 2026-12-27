// SPDX-License-Identifier: MIT
// AVICAP32.dll for PE32 and PE32+: the capture interface of Video for Windows.
// WXE has no driver for it, which is what a PC without a camera reports.
#include "dispatcher.h"

int WIN(capGetDriverDescriptionA, 20)
capGetDriverDescriptionA(u32 index, char *name, int name_size, char *version, int version_size) {
    (void)index;
    if (name && name_size > 0) *name = 0;
    if (version && version_size > 0) *version = 0;
    return 0;
}
int WIN(capGetDriverDescriptionW, 20)
capGetDriverDescriptionW(u32 index, u16 *name, int name_size, u16 *version, int version_size) {
    (void)index;
    if (name && name_size > 0) *name = 0;
    if (version && version_size > 0) *version = 0;
    return 0;
}
uintptr_t WIN(capCreateCaptureWindowA, 32)
capCreateCaptureWindowA(const char *title, u32 style, int x, int y, int width, int height, uintptr_t parent, int id) {
    (void)title, (void)style, (void)x, (void)y, (void)width, (void)height, (void)parent, (void)id;
    return SetLastError(1167), 0; // ERROR_DEVICE_NOT_CONNECTED
}
uintptr_t WIN(capCreateCaptureWindowW, 32)
capCreateCaptureWindowW(const u16 *title, u32 style, int x, int y, int width, int height, uintptr_t parent, int id) {
    (void)title;
    return capCreateCaptureWindowA(NULL, style, x, y, width, height, parent, id);
}
