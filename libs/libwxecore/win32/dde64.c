// SPDX-License-Identifier: MIT
// PE32+: messages between windows. There are no DDE conversations.
#include "calls64.h"

EXPORT int GetMenuBarInfo(Handle window, int object, int item, u32 *info) {
    (void)object, (void)item;
    return fail_with(!IsWindow(window) ? 1400 : !info || info[0] != 48 ? 87 : 50);
}
EXPORT int ChangeWindowMessageFilter(u32 message, u32 action) {
    (void)message;
    return fail_with(action == 1 || action == 2 ? 50 : 87);
}
EXPORT intptr_t ReuseDDElParam(intptr_t old, u32 in, u32 out, uintptr_t low, uintptr_t high) {
    (void)old, (void)in;
    if (out == 0x3e8) return (intptr_t)high; // WM_DDE_EXECUTE
    if (out != 0x3e2 && out != 0x3e4 && out != 0x3e5 && out != 0x3e7) return (intptr_t)((low & 0xffff) | (high & 0xffff) << 16);
    void *memory = GlobalAlloc(2, 2 * sizeof(uintptr_t));
    uintptr_t *pair = memory ? GlobalLock(memory) : NULL;
    if (!pair) return 0;
    pair[0] = low;
    pair[1] = high;
    GlobalUnlock(memory);
    return (intptr_t)memory;
}
// There are no DDE conversations, the library cannot be initialized.
EXPORT u32 DdeInitializeA(u32 *instance, void *callback, u32 flags, u32 reserved) {
    (void)callback, (void)flags;
    if (instance) *instance = 0;
    return !instance || reserved ? 0x4006 : 0x400f; // DMLERR_INVALIDPARAMETER, DMLERR_SYS_ERROR
}
EXPORT Handle DdeCreateStringHandleA(u32 instance, const char *text, int page) {
    return (void)instance, (void)text, (void)page, 0;
}
EXPORT int DdeFreeStringHandle(u32 instance, Handle text) { return (void)instance, (void)text, 0; }
EXPORT Handle DdeConnect(u32 instance, Handle service, Handle topic, void *context) {
    return (void)instance, (void)service, (void)topic, (void)context, 0;
}
EXPORT int DdeDisconnect(Handle conversation) { return (void)conversation, 0; }
EXPORT u32 DdeQueryConvInfo(Handle conversation, u32 id, void *info) { return (void)conversation, (void)id, (void)info, 0; }
EXPORT Handle DdeClientTransaction(void *data, u32 n, Handle conversation, Handle item, u32 format, u32 type, u32 wait, u32 *result) {
    (void)data, (void)n, (void)conversation, (void)item, (void)format, (void)type, (void)wait;
    if (result) *result = 0;
    return 0;
}
