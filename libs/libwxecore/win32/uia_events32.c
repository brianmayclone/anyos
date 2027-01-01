// SPDX-License-Identifier: MIT
// UI Automation on PE32: what providers tell their listeners. There are no
// listeners, see UiaClientsAreListening, so that every event has been
// delivered to all of them and no provider is in use.
#include "runtime.h"
int __stdcall IsWindow(u32);
typedef struct { u32 words[4]; } Variant;
#pragma clang diagnostic ignored "-Wunused-parameter"
#define EVENT(name, bytes, ...) \
    u32 WIN(name, bytes) name(void *provider, ##__VA_ARGS__) { return provider ? 0 : 0x80070057u; }
EVENT(UiaRaiseAutomationEvent, 8, int event)
EVENT(UiaRaiseStructureChangedEvent, 16, int kind, const int *ids, int count)
EVENT(UiaRaiseTextEditTextChangedEvent, 12, int kind, const void *texts)
EVENT(UiaRaiseChangesEvent, 12, int count, const void *changes)
EVENT(UiaRaiseNotificationEvent, 20, int kind, int processing, const u16 *text, const u16 *activity)
EVENT(UiaRaiseAutomationPropertyChangedEvent, 40, int property, Variant before, Variant after)
EVENT(UiaDisconnectProvider, 4)
u32 WIN(UiaDisconnectAllProviders, 0) UiaDisconnectAllProviders(void) { return 0; }
// The answer to WM_GETOBJECT: 0 lets the window go on without a provider.
int WIN(UiaReturnRawElementProvider, 16)
UiaReturnRawElementProvider(u32 window, u32 wparam, int lparam, void *provider) { return 0; }
u32 WIN(UiaHostProviderFromHwnd, 8) UiaHostProviderFromHwnd(u32 window, void **out) {
    if (!out) return 0x80070057;
    *out = NULL;
    return IsWindow(window) ? 0x80004001 : 0x80070006;
}
