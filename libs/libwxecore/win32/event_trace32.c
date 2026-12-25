// SPDX-License-Identifier: MIT
// Event tracing sessions of PE32 programs. anyOS keeps no trace of the system,
// so no session starts and no trace opens. Programs then go on without one.
#include "runtime.h"
enum { NOT_SUPPORTED = 50, NO_SESSION = 4201 }; // ERROR_WMI_INSTANCE_NOT_FOUND
u32 WIN(StartTraceA, 12) StartTraceA(uint64_t *session, const char *name, void *properties) {
    if (!session || !name || !properties) return 87;
    *session = 0;
    return NOT_SUPPORTED;
}
u32 WIN(StopTraceA, 16) StopTraceA(uint64_t session, const char *name, void *properties) {
    (void)session, (void)name;
    return properties ? NO_SESSION : 87;
}
u32 WIN(EnableTrace, 24) EnableTrace(u32 enable, u32 flags, u32 level, const void *provider, uint64_t session) {
    (void)enable, (void)flags, (void)level, (void)session;
    return provider ? NO_SESSION : 87;
}
uint64_t WIN(OpenTraceA, 4) OpenTraceA(void *file) {
    SetLastError(file ? NOT_SUPPORTED : 87);
    return UINT64_MAX; // INVALID_PROCESSTRACE_HANDLE
}
u32 WIN(ProcessTrace, 16) ProcessTrace(const uint64_t *traces, u32 count, const void *start, const void *end) {
    (void)traces, (void)count, (void)start, (void)end;
    return 6;
}
u32 WIN(CloseTrace, 8) CloseTrace(uint64_t trace) {
    (void)trace;
    return 6;
}
