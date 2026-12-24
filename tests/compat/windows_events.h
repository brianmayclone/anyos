// Provider lifetime and descriptor layout on PE32 and PE32+.
typedef void(__stdcall *Enable)(const void *, u32, unsigned char, uint64_t, uint64_t, void *, u32 *);
API uintptr_t RegisterEventSourceW(const uint16_t *, const uint16_t *);
API int DeregisterEventSource(uintptr_t);
API int ReportEventW(uintptr_t, uint16_t, uint16_t, u32, const void *, uint16_t, u32, const void *, const void *);
API u32 EventRegister(const u32 *, Enable, u32 *, uint64_t *);
API u32 EventUnregister(uint64_t);
API u32 EventSetInformation(uint64_t, u32, const void *, u32);
API u32 EventWriteTransfer(uint64_t, const void *, const u32 *, const u32 *, u32, const void *);
API int EventEnabled(uint64_t, const void *);
API u32 EventWrite(uint64_t, const void *, u32, const void *);
static void __stdcall enable(const void *src, u32 active, unsigned char level, uint64_t any, uint64_t all,
                             void *filter, u32 *calls) {
    (void)src;
    (void)level;
    (void)any;
    (void)all;
    (void)filter;
    *calls = (*calls << 1) + active;
}
static int event_test(void) {
    uintptr_t source = RegisterEventSourceW(0, L"WXE probe");
    if (!source || RegisterEventSourceW(L"remote", L"WXE probe") ||
        !ReportEventW(source, 4, 0, 1, 0, 0, 0, 0, 0) ||
        !DeregisterEventSource(source) || DeregisterEventSource(source))
        return 0;
    static const u32 guid[] = {1, 2, 3, 4};
    static const u32 event[] = {7, 0, 0, 0};
    static const unsigned char traits[] = {4, 0, 'A', 0};
    uint64_t first, second;
    struct { uint64_t address; u32 bytes, reserved; } data = {(uintptr_t)traits, sizeof traits, 0};
    u32 calls = 0;
    if (!SetEnvironmentVariableW(L"WXE_TRACE_ETW", 0) || EventRegister(guid, enable, &calls, &first) ||
        calls || EventEnabled(first, event) || EventWrite(first, event, 0, 0) || EventUnregister(first))
        return 0;
    if (!SetEnvironmentVariableW(L"WXE_TRACE_ETW", L"1") || EventRegister(guid, enable, &calls, &second) ||
        calls != 1 || !EventEnabled(second, event) || EventSetInformation(second, 2, traits, sizeof traits) ||
        EventWrite(second, event, 0, 0) || EventWriteTransfer(second, event, guid, guid, 1, &data) ||
        EventWrite(second, event, 129, &data) != 87 || EventWrite(first, event, 0, 0) != 87 ||
        EventUnregister(second) ||
        EventUnregister(second) != 87 || calls != 2 || first == second)
        return 0;
    return SetEnvironmentVariableW(L"WXE_TRACE_ETW", 0);
}
