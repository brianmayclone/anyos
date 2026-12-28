// SPDX-License-Identifier: MIT
// Event tracing sessions. anyOS keeps no trace of the system,
// so no session starts and no trace opens. Programs then go on without one.
#include "dispatcher.h"
enum { NOT_SUPPORTED = 50, NO_SESSION = 4201 }; // ERROR_WMI_INSTANCE_NOT_FOUND
u32 WIN(StartTraceA, 12) StartTraceA(uint64_t *session, const char *name, void *properties) {
    if (!session || !name || !properties) return 87;
    *session = 0;
    return NOT_SUPPORTED;
}
u32 WIN(StartTraceW, 12) StartTraceW(uint64_t *session, const u16 *name, void *properties) {
    return StartTraceA(session, (const char *)name, properties);
}
u32 WIN(StopTraceA, 16) StopTraceA(uint64_t session, const char *name, void *properties) {
    (void)session, (void)name;
    return properties ? NO_SESSION : 87;
}
// Asks about, changes or ends a session (codes 0 to 3).
u32 WIN(ControlTraceW, 20) ControlTraceW(uint64_t session, const u16 *name, void *properties, u32 code) {
    (void)session, (void)name;
    return properties && code <= 3 ? NO_SESSION : 87;
}
u32 WIN(EnableTrace, 24) EnableTrace(u32 enable, u32 flags, u32 level, const void *provider, uint64_t session) {
    (void)enable, (void)flags, (void)level, (void)session;
    return provider ? NO_SESSION : 87;
}
u32 WIN(EnableTraceEx, 48)
    EnableTraceEx(const void *provider, const void *source, uint64_t session, u32 enable, unsigned char level,
                  uint64_t any, uint64_t all, u32 property, const void *filter) {
    (void)source, (void)session, (void)level, (void)any, (void)all, (void)property, (void)filter;
    return provider && enable <= 1 ? NO_SESSION : 87;
}
u32 WIN(EnableTraceEx2, 44)
    EnableTraceEx2(uint64_t session, const void *provider, u32 control, unsigned char level, uint64_t any, uint64_t all,
                   u32 timeout, const void *parameters) {
    (void)session, (void)level, (void)any, (void)all, (void)timeout, (void)parameters;
    return provider && control <= 2 ? NO_SESSION : 87;
}
uint64_t WIN(OpenTraceA, 4) OpenTraceA(void *file) {
    SetLastError(file ? NOT_SUPPORTED : 87);
    return UINT64_MAX; // INVALID_PROCESSTRACE_HANDLE
}
uint64_t WIN(OpenTraceW, 4) OpenTraceW(void *file) { return OpenTraceA(file); }
u32 WIN(ProcessTrace, 16) ProcessTrace(const uint64_t *traces, u32 count, const void *start, const void *end) {
    (void)traces, (void)count, (void)start, (void)end;
    return 6;
}
u32 WIN(CloseTrace, 8) CloseTrace(uint64_t trace) {
    (void)trace;
    return 6;
}
