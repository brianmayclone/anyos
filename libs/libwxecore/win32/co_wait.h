// SPDX-License-Identifier: MIT
// COM waits use the regular dispatcher so auto-reset objects are consumed
// exactly once. An STA must also service synchronous calls while it waits.
extern u32 wxe_com_ro_settings(void);
extern int wxe_pump_activation(void);
extern u32 __stdcall CoGetApartmentType(int *, int *);
#ifdef _M_IX86
u32 __stdcall GetLastError(void);
intptr_t __stdcall DispatchMessageW(const WinMessage *);
#else
DISPATCH_IMPORT u32 GetLastError(void);
#endif

u32 WIN(CoWaitForMultipleHandles, 20)
    CoWaitForMultipleHandles(u32 flags, u32 ms, u32 n, const uintptr_t *handles, u32 *index) {
    if (!handles || !index || n > 64 || (flags & ~31u)) return 0x80070057;
    *index = 0;
    if (!n) return 0x80010120; // RPC_E_NO_SYNC
    int apt, qualifier;
    int sta = !CoGetApartmentType(&apt, &qualifier) && (apt == 0 || apt == 3);
    u32 start = GetTickCount();
    // The kernel cannot wait for all of them or for things that are no objects
    // of its own, and for messages at once. An APC is news for its thread.
    int native = !(flags & 1);
    for (u32 i = 0; i < n; ++i) native &= (u32)(handles[i] >> 24) == 0x52;
    for (;;) {
        u32 seen = news_number();
        u32 status = WaitForMultipleObjectsEx(n, handles, flags & 1, sta ? 0 : ms, flags & 2);
        if (status == UINT32_MAX) return 0x80070000 | (GetLastError() & 0xffff);
        if (status != 258) {
            *index = status;
            return 0;
        }
        if (!sta || (ms != UINT32_MAX && GetTickCount() - start >= ms))
            return 0x80010115; // RPC_S_CALLPENDING
        if (wxe_pump_activation() || dispatch_sent()) continue;
        if (flags & 16) {
            // Leave WM_QUIT and thread messages for the outer loop.
            WinMessage m;
            u32 modal = wxe_com_ro_settings();
            if (peek_filtered(&m, 0, 0, 0, 0, modal) && m.h && m.msg != 0x12 &&
                peek_filtered(&m, m.h, m.msg, m.msg, 1, modal)) {
                DispatchMessageW(&m);
                continue;
            }
        }
        u32 waited = native ? n : 0, spent = GetTickCount() - start;
        // Timers matter when window messages are dispatched.
        u32 left = !native ? NEWS_FOREIGN : flags & 16 ? loop_pause() : NEWS_ANSWER;
        if (ms != UINT32_MAX) {
            u32 rest = spent < ms ? ms - spent : 0;
            if (left > rest) left = rest;
        }
        status = news_wait(seen, waited, handles, left);
        if (status < waited || (status >= 0x80 && status < 0x80 + waited)) { // taken, or abandoned
            *index = status;
            return 0;
        }
    }
}
