// SPDX-License-Identifier: MIT
// WINSPOOL.DRV for i386 programs. WXE has no printers: lists are empty and
// every printer name is unknown.
#include "runtime.h"

void __stdcall SetLastError(u32);
static int refuse(u32 error) {
    SetLastError(error);
    return 0;
}
enum { NO_FILE = 2, BAD_HANDLE = 6, BAD_ARGUMENT = 87, NO_PRINTER = 1801 };

static int list(u32 *needed, u32 *count) {
    if (!needed || !count) return refuse(BAD_ARGUMENT);
    *needed = *count = 0;
    return 1;
}
int WIN(EnumPrintersA, 28) EnumPrintersA(u32 flags, const char *name, u32 level, void *out, u32 size,
                                        u32 *needed, u32 *count) {
    return (void)flags, (void)name, (void)level, (void)out, (void)size, list(needed, count);
}
int WIN(EnumPrintersW, 28) EnumPrintersW(u32 flags, const u16 *name, u32 level, void *out, u32 size,
                                        u32 *needed, u32 *count) {
    return (void)flags, (void)name, (void)level, (void)out, (void)size, list(needed, count);
}
int WIN(GetDefaultPrinterA, 8) GetDefaultPrinterA(char *name, u32 *size) {
    return (void)name, refuse(size ? NO_FILE : BAD_ARGUMENT);
}
int WIN(GetDefaultPrinterW, 8) GetDefaultPrinterW(u16 *name, u32 *size) {
    return (void)name, refuse(size ? NO_FILE : BAD_ARGUMENT);
}
int WIN(OpenPrinterA, 12) OpenPrinterA(const char *name, u32 *handle, const void *defaults) {
    if (handle) *handle = 0;
    return (void)name, (void)defaults, refuse(handle ? NO_PRINTER : BAD_ARGUMENT);
}
int WIN(OpenPrinterW, 12) OpenPrinterW(const u16 *name, u32 *handle, const void *defaults) {
    return OpenPrinterA((const char *)name, handle, defaults);
}
int WIN(ClosePrinter, 4) ClosePrinter(u32 handle) { return (void)handle, refuse(BAD_HANDLE); }
int WIN(DocumentPropertiesW, 24)
DocumentPropertiesW(u32 window, u32 handle, const u16 *name, void *out, const void *in, u32 mode) {
    (void)window, (void)handle, (void)name, (void)out, (void)in, (void)mode;
    refuse(BAD_HANDLE);
    return -1;
}
int WIN(DocumentPropertiesA, 24)
DocumentPropertiesA(u32 window, u32 handle, const char *name, void *out, const void *in, u32 mode) {
    return (void)name, DocumentPropertiesW(window, handle, NULL, out, in, mode);
}
int WIN(EnumPortsA, 24) EnumPortsA(const char *name, u32 level, void *out, u32 size, u32 *needed, u32 *count) {
    return (void)name, (void)level, (void)out, (void)size, list(needed, count);
}
int WIN(EnumPortsW, 24) EnumPortsW(const u16 *name, u32 level, void *out, u32 size, u32 *needed, u32 *count) {
    return (void)name, (void)level, (void)out, (void)size, list(needed, count);
}
