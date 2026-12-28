// SPDX-License-Identifier: MIT
// Whether Windows may raise the priority of a program or a thread for a short
// time. The scheduler of anyOS never does, whatever a program prefers.
// PE32 and PE32+.
#include "dispatcher.h"
DISPATCH_IMPORT u32 __stdcall GetProcessId(DispatchHandle);
DISPATCH_IMPORT u32 __stdcall GetThreadId(DispatchHandle);

static int report(int *disabled, int known) {
    if (known) *disabled = 1;
    return known;
}
int WIN(GetProcessPriorityBoost, 8) GetProcessPriorityBoost(DispatchHandle process, int *disabled) {
    if (!disabled) return SetLastError(87), 0;
    return report(disabled, GetProcessId(process) != 0);
}
int WIN(SetProcessPriorityBoost, 8) SetProcessPriorityBoost(DispatchHandle process, int disable) {
    return (void)disable, GetProcessId(process) != 0;
}
int WIN(GetThreadPriorityBoost, 8) GetThreadPriorityBoost(DispatchHandle thread, int *disabled) {
    if (!disabled) return SetLastError(87), 0;
    return report(disabled, GetThreadId(thread) != 0);
}
int WIN(SetThreadPriorityBoost, 8) SetThreadPriorityBoost(DispatchHandle thread, int disable) {
    return (void)disable, GetThreadId(thread) != 0;
}
