// SPDX-License-Identifier: MIT
// UI Automation on PE32+: what providers tell their listeners. There are no
// listeners, see UiaClientsAreListening, so that every event has been
// delivered to all of them and no provider is in use.
#include "calls64.h"
#define EVENT(name, ...) EXPORT u32 name(void *provider, ##__VA_ARGS__) { return provider ? 0 : 0x80070057u; }
#pragma clang diagnostic ignored "-Wunused-parameter"
EVENT(UiaRaiseAutomationEvent, int event)
EVENT(UiaRaiseStructureChangedEvent, int kind, const int *ids, int count)
EVENT(UiaRaiseTextEditTextChangedEvent, int kind, const void *texts)
EVENT(UiaRaiseChangesEvent, int count, const void *changes)
EVENT(UiaRaiseNotificationEvent, int kind, int processing, const u16 *text, const u16 *activity)
// The two values are VARIANTs, which arrive as addresses.
EVENT(UiaRaiseAutomationPropertyChangedEvent, int property, const void *before, const void *after)
EVENT(UiaDisconnectProvider)
EXPORT u32 UiaDisconnectAllProviders(void) { return 0; }
// The answer to WM_GETOBJECT: 0 lets the window go on without a provider.
EXPORT intptr_t UiaReturnRawElementProvider(Handle window, uintptr_t wparam, intptr_t lparam, void *provider) { return 0; }
