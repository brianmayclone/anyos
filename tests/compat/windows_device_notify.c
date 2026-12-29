// SPDX-License-Identifier: MIT
// Start with an empty qemu-xhci controller. Add usb-mouse after WATCH_READY,
// then delete that device after WATCH_ARRIVED.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#ifdef _M_IX86
#define CALL __stdcall
#else
#define CALL
#endif
#define API __declspec(dllimport)
API H CALL GetModuleHandleA(const char *);
API W CALL RegisterClassExW(const void *);
API H CALL CreateWindowExW(U, H, const W *, U, int, int, int, int, H, H, H, H);
API H CALL DefWindowProcW(H, U, H, H);
API int CALL DestroyWindow(H);
API H CALL RegisterDeviceNotificationW(H, const void *, U);
API H CALL RegisterDeviceNotificationA(H, const void *, U);
API int CALL UnregisterDeviceNotification(H);
API int CALL PeekMessageW(void *, H, U, U, U);
API U CALL MsgWaitForMultipleObjectsEx(U, const H *, U, U, U);
API void CALL OutputDebugStringA(const char *);
API __declspec(noreturn) void CALL ExitProcess(U);

static U arrivals, removals;
static H CALL proc(H h, U msg, H event, H data) {
    if (msg != 0x219) return DefWindowProcW(h, msg, event, data);
    if (!data) ExitProcess(4);
    U *packet = (U *)data;
    W *path = (W *)(packet + 7);
    if (packet[0] < 80 || packet[1] != 5 || packet[3] != 0xa5dcbf10 ||
        path[0] != '\\' || path[4] != 'U' || path[11] != '_' || path[16] != '&' ||
        path[25] != '#' || path[32] != '#') ExitProcess(4);
    if (event == 0x8000) {
        ++arrivals;
        OutputDebugStringA("WATCH_ARRIVED\n");
    } else if (event == 0x8004) ++removals;
    else ExitProcess(5);
    return 1;
}

void mainCRTStartup(void) {
    H module = GetModuleHandleA(0);
#ifdef _M_IX86
    H wc[12] = {48, 0, (H)proc, 0, 0, module, 0, 0, 0, 0, (H)L"DeviceWatch", 0};
#else
    H wc[10] = {80, (H)proc, 0, module, 0, 0, 0, 0, (H)L"DeviceWatch", 0};
#endif
    W atom = RegisterClassExW(wc);
    H h = CreateWindowExW(0, atom, L"USB watch", 0x90000000, 50, 80, 320, 80, 0, 0, module, 0);
    if (!h || !atom) ExitProcess(1);
    U filter[] = {32, 5, 0, 0, 0, 0, 0, 0};
    if (RegisterDeviceNotificationW(0, filter, 4) || RegisterDeviceNotificationW(h, filter, 1) ||
        RegisterDeviceNotificationA(h, 0, 0)) ExitProcess(2);
    H ignored = RegisterDeviceNotificationA(h, filter, 0);
    U usb[] = {32, 5, 0, 0xa5dcbf10, 0x11d26530, 0xc0001f90, 0xed51b94f, 0};
    H token = RegisterDeviceNotificationW(h, usb, 0);
    if (!ignored || !token || ignored == token) ExitProcess(3);
    OutputDebugStringA("WATCH_READY\n");
    for (U i = 0; i < 3000 && !removals; ++i) {
        H message[8];
        PeekMessageW(message, 0, 0, 0, 1);
        if (MsgWaitForMultipleObjectsEx(0, 0, 10, 0x40, 0) == ~0u) ExitProcess(8);
    }
    if (arrivals != 1 || removals != 1) ExitProcess(6);
    if (!UnregisterDeviceNotification(token) || UnregisterDeviceNotification(token) ||
        !DestroyWindow(h) || UnregisterDeviceNotification(ignored)) ExitProcess(7);
    ExitProcess(0);
}
