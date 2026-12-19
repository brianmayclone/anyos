// SPDX-License-Identifier: MIT
// The Windows licensing client is separate from application activation.
// anyOS has no Windows product policy. Do not infer policies or rights
// from arbitrary registry values, filenames or the OS version.
#include "dispatcher.h"

extern uintptr_t __stdcall OpenSCManagerW(const u16 *, const u16 *, u32);
extern uintptr_t __stdcall OpenServiceW(uintptr_t, const u16 *, u32);
extern int __stdcall QueryServiceStatus(uintptr_t, u32 *);
extern int __stdcall CloseServiceHandle(uintptr_t);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);

u32 __stdcall GetFileType(uintptr_t);

enum { BAD_ARGUMENT = 0x80070057u, POLICY_MISSING = 0xc004f012u };

u32 WIN(SLGetWindowsInformationDWORD, 8)
    SLGetWindowsInformationDWORD(const u16 *name, u32 *out) {
    if (!name || !*name || !out)
        return BAD_ARGUMENT;
    return POLICY_MISSING;
}

u32 WIN(SLGetWindowsInformation, 16)
    SLGetWindowsInformation(const u16 *name, u32 *kind, u32 *size, void **data) {
    if (!name || !*name || !size || !data)
        return BAD_ARGUMENT;
    if (kind) *kind = 0;
    *size = 0;
    *data = NULL;
    return POLICY_MISSING;
}

static u32 service_error(void) {
    u32 e = GetLastError();
    return e ? 0x80070000u | (e & 0xffffu) : 0x80004005u;
}

static u32 service_status(void) {
    uintptr_t scm = OpenSCManagerW(NULL, NULL, 1); // SC_MANAGER_CONNECT
    if (!scm)
        return service_error();
    uintptr_t service = OpenServiceW(scm, L"sppsvc", 4); // SERVICE_QUERY_STATUS
    u32 result = service ? 0 : service_error();
    CloseServiceHandle(scm);
    if (!service)
        return result;
    u32 status[7];
    if (!QueryServiceStatus(service, status))
        result = service_error();
    else if (status[1] != 4) // SERVICE_RUNNING
        result = 0x80070426u; // ERROR_SERVICE_NOT_ACTIVE
    else
        // SCM registration alone cannot establish an SPP context.
        result = 0x80004001u; // E_NOTIMPL: no licensing RPC transport
    CloseServiceHandle(service);
    return result;
}

u32 WIN(SLOpen, 4) SLOpen(uintptr_t *out) {
    if (!out)
        return BAD_ARGUMENT;
    *out = 0;
    return service_status();
}

u32 WIN(SLDepositMigrationBlob, 4) SLDepositMigrationBlob(uintptr_t file) {
    if (!file || file == ~(uintptr_t)0 || GetFileType(file) != 1)
        return BAD_ARGUMENT;
    // Without an SPP transport, leave the caller's file and state untouched.
    return service_status();
}
