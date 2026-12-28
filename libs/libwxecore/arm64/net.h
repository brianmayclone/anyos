// SPDX-License-Identifier: MIT
// Shared overlapped I/O also supports completion ports. The native ARM64
// runtime only exposes event completion; do not make loading WS2_32 depend
// on a port dispatcher or publish the internal port-binding entry point.
__declspec(dllimport) uintptr_t GetModuleHandleW(const uint16_t *);
__declspec(dllimport) void *GetProcAddress(uintptr_t, const char *);

static int PostQueuedCompletionStatus(Socket port, unsigned count, uintptr_t key, uintptr_t ov) {
    typedef int (*Post)(Socket, unsigned, uintptr_t, uintptr_t);
    uintptr_t module = GetModuleHandleW((const uint16_t *)L"kernel32.dll");
    Post post = module ? (Post)GetProcAddress(module, "PostQueuedCompletionStatus") : 0;
    if (post) return post(port, count, key, ov);
    SetLastError(120); // ERROR_CALL_NOT_IMPLEMENTED
    return 0;
}
