// SPDX-License-Identifier: MIT
// Windows Error Reporting (kernel32 and wer.dll). anyOS never sends fault
// reports. What programs register for one is only checked, and a report that
// is submitted gives the result WerDisabled, as with reporting turned off.
#include "dispatcher.h"
#define BAD 0x80070057u
#define BAD_HANDLE 0x80070006u
#ifdef _M_IX86
u32 __stdcall GetProcessId(uintptr_t);
#else
DISPATCH_IMPORT u32 GetProcessId(uintptr_t);
#endif

static int process_known(uintptr_t process) { return process == UINTPTR_MAX || GetProcessId(process); }

u32 WIN(WerRegisterFile, 12) WerRegisterFile(const u16 *path, u32 type, u32 flags) {
    return !path || !*path || !type || type > 4 || flags & ~3u ? BAD : 0;
}
u32 WIN(WerUnregisterFile, 4) WerUnregisterFile(const u16 *path) { return path && *path ? 0 : BAD; }
u32 WIN(WerRegisterCustomMetadata, 8) WerRegisterCustomMetadata(const u16 *key, const u16 *value) {
    return !key || !*key || !value ? BAD : 0;
}
u32 WIN(WerUnregisterCustomMetadata, 4) WerUnregisterCustomMetadata(const u16 *key) { return key && *key ? 0 : BAD; }
u32 WIN(WerRegisterAdditionalProcess, 8) WerRegisterAdditionalProcess(u32 process, u32 thread) {
    (void)thread;
    return process ? 0 : BAD;
}
u32 WIN(WerUnregisterAdditionalProcess, 4) WerUnregisterAdditionalProcess(u32 process) { return process ? 0 : BAD; }
u32 WIN(WerRegisterMemoryBlock, 8) WerRegisterMemoryBlock(const void *block, u32 size) {
    return block && size ? 0 : BAD;
}
u32 WIN(WerUnregisterMemoryBlock, 4) WerUnregisterMemoryBlock(const void *block) { return block ? 0 : BAD; }
static u32 report_flags;
u32 WIN(WerSetFlags, 4) WerSetFlags(u32 flags) {
    report_flags = flags;
    return 0;
}
u32 WIN(WerGetFlags, 8) WerGetFlags(uintptr_t process, u32 *flags) {
    if (!flags || !process_known(process)) return BAD;
    *flags = process == UINTPTR_MAX ? report_flags : 0;
    return 0;
}

// A report handle is a slot and its generation, never an address.
enum { REPORTS = 32 };
static u32 reports[REPORTS]; // odd while the slot is open
static int slot_of(uintptr_t handle, u32 *generation) {
    const uintptr_t slot = (handle & 0xff) - 1;
    if (slot >= REPORTS) return -1;
    *generation = __atomic_load_n(&reports[slot], __ATOMIC_ACQUIRE);
    return (*generation & 1) && ((uintptr_t)(*generation & 0x7fffff) << 8 | (slot + 1)) == handle ? (int)slot : -1;
}
static int is_report(uintptr_t handle) {
    u32 generation;
    return slot_of(handle, &generation) >= 0;
}
u32 WIN(WerReportCreate, 16) WerReportCreate(const u16 *event, u32 type, const u32 *information, uintptr_t *out) {
    if (!out) return BAD;
    *out = 0;
    if (!event || !*event || type > 5) return BAD;
    // Older sizes of WER_REPORT_INFORMATION are valid, too.
    if (information && (*information < 16 || *information > 8192)) return BAD;
    for (u32 i = 0; i < REPORTS; ++i) {
        u32 generation = __atomic_load_n(&reports[i], __ATOMIC_ACQUIRE);
        if (generation & 1 || !__atomic_compare_exchange_n(&reports[i], &generation, generation + 1, 0,
                                                           __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            continue;
        *out = (uintptr_t)((generation + 1) & 0x7fffff) << 8 | (i + 1);
        return 0;
    }
    return 0x8007000eu;
}
u32 WIN(WerReportSetParameter, 16)
WerReportSetParameter(uintptr_t report, u32 id, const u16 *name, const u16 *value) {
    (void)name;
    if (!is_report(report)) return BAD_HANDLE;
    return id > 9 || !value ? BAD : 0;
}
u32 WIN(WerReportAddFile, 16) WerReportAddFile(uintptr_t report, const u16 *path, u32 type, u32 flags) {
    if (!is_report(report)) return BAD_HANDLE;
    return !path || !*path || !type || type > 9 || flags & ~3u ? BAD : 0;
}
u32 WIN(WerReportSetUIOption, 12) WerReportSetUIOption(uintptr_t report, u32 option, const u16 *value) {
    if (!is_report(report)) return BAD_HANDLE;
    return !option || option > 12 || !value ? BAD : 0;
}
u32 WIN(WerReportAddDump, 28)
WerReportAddDump(uintptr_t report, uintptr_t process, uintptr_t thread, u32 type, const void *exception,
                 const void *options, u32 flags) {
    (void)thread, (void)exception, (void)options;
    if (!is_report(report)) return BAD_HANDLE;
    return !process_known(process) || !type || type > 4 || flags & ~1u ? BAD : 0;
}
u32 WIN(WerReportSubmit, 16) WerReportSubmit(uintptr_t report, u32 consent, u32 flags, u32 *result) {
    (void)flags;
    if (!is_report(report)) return BAD_HANDLE;
    if (!consent || consent > 4) return BAD;
    if (result) *result = 5; // WerDisabled
    return 0;
}
u32 WIN(WerReportCloseHandle, 4) WerReportCloseHandle(uintptr_t report) {
    u32 generation;
    const int slot = slot_of(report, &generation);
    return slot >= 0 && __atomic_compare_exchange_n(&reports[slot], &generation, generation + 1, 0, __ATOMIC_ACQ_REL,
                                                    __ATOMIC_ACQUIRE) ? 0 : BAD_HANDLE;
}
u32 WIN(WerAddExcludedApplication, 8) WerAddExcludedApplication(const u16 *name, int everyone) {
    (void)everyone;
    return name && *name ? 0 : BAD;
}
u32 WIN(WerRemoveExcludedApplication, 8) WerRemoveExcludedApplication(const u16 *name, int everyone) {
    (void)everyone;
    return name && *name ? 0 : BAD;
}
