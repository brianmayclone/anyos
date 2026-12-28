// SPDX-License-Identifier: MIT
// WINSPOOL.DRV for PE32+ programs. WXE has no printers yet: lists are empty,
// every printer name is unknown and no printer handle exists. Programs then
// lay pages out for the screen.
#include "dispatcher.h"
typedef uint8_t u8;
typedef uintptr_t Handle;
DISPATCH_IMPORT void SetLastError(u32);
#define API __declspec(dllexport)
#define UNUSED(x) ((void)(x))
enum { NO_FILE = 2, BAD_HANDLE = 6, NOT_SUPPORTED = 50, BAD_ARGUMENT = 87, NO_DRIVER = 1797, NO_PRINTER = 1801 };

static int refuse(u32 error) {
    SetLastError(error);
    return 0;
}
static int nothing(u32 *needed, u32 *count) {
    if (!needed || !count) return refuse(BAD_ARGUMENT);
    *needed = *count = 0;
    return 1;
}
static int no_handle(u32 *needed) {
    if (needed) *needed = 0;
    return refuse(BAD_HANDLE);
}

API int EnumPrintersW(u32 flags, const void *name, u32 level, void *out, u32 size, u32 *needed, u32 *count) {
    UNUSED(flags); UNUSED(name); UNUSED(level); UNUSED(out); UNUSED(size);
    return nothing(needed, count);
}
API int EnumPrintersA(u32 flags, const void *name, u32 level, void *out, u32 size, u32 *needed, u32 *count) {
    return EnumPrintersW(flags, name, level, out, size, needed, count);
}
API int EnumPortsW(const void *server, u32 level, void *out, u32 size, u32 *needed, u32 *count) {
    UNUSED(server); UNUSED(level); UNUSED(out); UNUSED(size);
    return nothing(needed, count);
}
API int EnumPortsA(const void *server, u32 level, void *out, u32 size, u32 *needed, u32 *count) {
    return EnumPortsW(server, level, out, size, needed, count);
}
API int GetDefaultPrinterW(void *name, u32 *size) {
    UNUSED(name);
    return refuse(size ? NO_FILE : BAD_ARGUMENT);
}
API int GetDefaultPrinterA(void *name, u32 *size) { return GetDefaultPrinterW(name, size); }
API int SetDefaultPrinterW(const void *name) { return UNUSED(name), refuse(NO_PRINTER); }
API int SetDefaultPrinterA(const void *name) { return SetDefaultPrinterW(name); }
API int AddPrinterConnectionW(const void *name) { return refuse(name ? NO_PRINTER : BAD_ARGUMENT); }
API int AddPrinterConnectionA(const void *name) { return AddPrinterConnectionW(name); }

API int OpenPrinterW(const void *name, Handle *printer, const void *defaults) {
    UNUSED(name); UNUSED(defaults);
    if (!printer) return refuse(BAD_ARGUMENT);
    *printer = 0;
    return refuse(NO_PRINTER);
}
API int OpenPrinterA(const void *name, Handle *printer, const void *defaults) {
    return OpenPrinterW(name, printer, defaults);
}
API int ClosePrinter(Handle printer) { return UNUSED(printer), refuse(BAD_HANDLE); }
API int GetPrinterW(Handle printer, u32 level, void *out, u32 size, u32 *needed) {
    UNUSED(printer); UNUSED(level); UNUSED(out); UNUSED(size);
    return no_handle(needed);
}
API int GetPrinterA(Handle printer, u32 level, void *out, u32 size, u32 *needed) {
    return GetPrinterW(printer, level, out, size, needed);
}
API int GetPrinterDriverW(Handle printer, const void *system, u32 level, void *out, u32 size, u32 *needed) {
    UNUSED(printer); UNUSED(system); UNUSED(level); UNUSED(out); UNUSED(size);
    return no_handle(needed);
}
API int GetPrinterDriverA(Handle printer, const void *system, u32 level, void *out, u32 size, u32 *needed) {
    return GetPrinterDriverW(printer, system, level, out, size, needed);
}
API int EnumJobsW(Handle printer, u32 first, u32 most, u32 level, void *out, u32 size, u32 *needed, u32 *count) {
    UNUSED(printer); UNUSED(first); UNUSED(most); UNUSED(level); UNUSED(out); UNUSED(size);
    if (count) *count = 0;
    return no_handle(needed);
}
API int EnumJobsA(Handle printer, u32 first, u32 most, u32 level, void *out, u32 size, u32 *needed, u32 *count) {
    return EnumJobsW(printer, first, most, level, out, size, needed, count);
}
API u32 StartDocPrinterW(Handle printer, u32 level, const void *info) {
    UNUSED(printer); UNUSED(level); UNUSED(info);
    return (u32)refuse(BAD_HANDLE);
}
API u32 StartDocPrinterA(Handle printer, u32 level, const void *info) {
    return StartDocPrinterW(printer, level, info);
}
API int EndDocPrinter(Handle printer) { return UNUSED(printer), refuse(BAD_HANDLE); }
API int StartPagePrinter(Handle printer) { return UNUSED(printer), refuse(BAD_HANDLE); }
API int EndPagePrinter(Handle printer) { return UNUSED(printer), refuse(BAD_HANDLE); }
API int AbortPrinter(Handle printer) { return UNUSED(printer), refuse(BAD_HANDLE); }
API int WritePrinter(Handle printer, const void *data, u32 size, u32 *written) {
    UNUSED(printer); UNUSED(data); UNUSED(size);
    return no_handle(written);
}

// Sends a command to a port or its monitor. The result is in *status, too.
API int XcvDataW(Handle port, const void *command, const void *in, u32 in_size, void *out, u32 out_size, u32 *needed,
                 u32 *status) {
    UNUSED(port); UNUSED(command); UNUSED(in); UNUSED(in_size); UNUSED(out); UNUSED(out_size);
    if (status) *status = BAD_HANDLE;
    return no_handle(needed);
}

// There is no print service that takes a new printer or driver.
API Handle AddPrinterW(const void *server, u32 level, const void *printer) {
    UNUSED(server); UNUSED(level);
    return (Handle)refuse(printer ? NOT_SUPPORTED : BAD_ARGUMENT);
}
API int DeletePrinter(Handle printer) { return UNUSED(printer), refuse(BAD_HANDLE); }
API int DeletePrinterDriverExW(const void *server, const void *system, const void *driver, u32 flags, u32 version) {
    UNUSED(server); UNUSED(system); UNUSED(flags); UNUSED(version);
    return refuse(driver ? NO_DRIVER : BAD_ARGUMENT);
}
// These two return an HRESULT.
API u32 UploadPrinterDriverPackageW(const void *server, const void *file, const void *system, u32 flags, Handle window,
                                    void *target, u32 *length) {
    UNUSED(server); UNUSED(file); UNUSED(system); UNUSED(flags); UNUSED(window); UNUSED(target); UNUSED(length);
    return 0x80070000u | NOT_SUPPORTED;
}
API u32 InstallPrinterDriverFromPackageW(const void *server, const void *file, const void *driver, const void *system,
                                         u32 flags) {
    UNUSED(server); UNUSED(file); UNUSED(driver); UNUSED(system); UNUSED(flags);
    return 0x80070000u | NOT_SUPPORTED;
}

// Both report a failure as a negative number.
API int DocumentPropertiesW(Handle window, Handle printer, const void *name, void *out, const void *in, u32 mode) {
    UNUSED(window); UNUSED(printer); UNUSED(name); UNUSED(out); UNUSED(in); UNUSED(mode);
    return refuse(BAD_HANDLE) - 1;
}
API int DocumentPropertiesA(Handle window, Handle printer, const void *name, void *out, const void *in, u32 mode) {
    return DocumentPropertiesW(window, printer, name, out, in, mode);
}
API int DeviceCapabilitiesW(const void *device, const void *port, u16 what, void *out, const void *mode) {
    UNUSED(device); UNUSED(port); UNUSED(what); UNUSED(out); UNUSED(mode);
    return refuse(NO_PRINTER) - 1;
}
API int DeviceCapabilitiesA(const void *device, const void *port, u16 what, void *out, const void *mode) {
    return DeviceCapabilitiesW(device, port, what, out, mode);
}

// DEVMODE: dmSize and dmDriverExtra follow the device name and two versions.
static int valid_mode(const u8 *mode, uint64_t size, u32 at) {
    if (!mode || size < at + 4) return refuse(BAD_ARGUMENT);
    u32 fixed = *(const u16 *)(mode + at), extra = *(const u16 *)(mode + at + 2);
    if (fixed < at + 4 || (uint64_t)fixed + extra > size) return refuse(BAD_ARGUMENT);
    return 1;
}
API int IsValidDevmodeW(const void *mode, uint64_t size) { return valid_mode(mode, size, 68); }
API int IsValidDevmodeA(const void *mode, uint64_t size) { return valid_mode(mode, size, 36); }
