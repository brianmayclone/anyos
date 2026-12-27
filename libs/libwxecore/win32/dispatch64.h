// SPDX-License-Identifier: MIT
// DispatchMessage of the PE32+ surface. The kernel knows the procedures of the
// windows that the program paints itself. A control drawn by the desktop has
// one only if the program put it before the control, and that is known here.
DISPATCH_IMPORT uintptr_t WxeDispatchMessageW(const WinMessage *);
DISPATCH_IMPORT uintptr_t WxeDispatchMessageA(const WinMessage *);

// Whether the message belongs to such a procedure, and what it answered.
static int control_dispatched(const WinMessage *message, uintptr_t *result) {
    enum { CONTROLS = 0x40000000 }; // handles of children start here
    if (!message || message->h < CONTROLS) return 0;
    if (message->msg == 0x113 && message->l) return 0; // a TIMERPROC
    enter();
    const Window64 *b = binding(message->h);
    const u32 serial = b && !b->proc && b->front && b->tid == me() ? b->serial : 0;
    leave();
    if (!serial) return 0;
    *result = call_bound(message->h, serial, message->msg, message->w, message->l);
    return 1;
}
__declspec(dllexport) uintptr_t DispatchMessageW(const WinMessage *message) {
    uintptr_t result;
    return control_dispatched(message, &result) ? result : WxeDispatchMessageW(message);
}
__declspec(dllexport) uintptr_t DispatchMessageA(const WinMessage *message) {
    uintptr_t result;
    return control_dispatched(message, &result) ? result : WxeDispatchMessageA(message);
}
