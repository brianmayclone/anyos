// SPDX-License-Identifier: MIT
// Process-local USER32 suspend/resume recipients. WXE accepts power
// broadcasts through its message dispatcher. Native ACPI transitions do
// not yet originate Windows messages.
typedef u32 (__stdcall *PowerCallback)(void *, u32, void *);
typedef struct { PowerCallback callback; void *context; } PowerParameters;
typedef struct {
    uintptr_t token, window;
    PowerParameters parameters;
    int setting; // One power setting instead of suspend and resume
} PowerRecipient;
enum { POWER_SLOTS = 64 };
#ifdef _M_X64
#define POWER_TOKEN ((uintptr_t)0x574e000000000000)
#define POWER_MASK ((uintptr_t)0xffffffffffff)
#define power_window(h) (binding(h) != NULL)
#else
#define POWER_TOKEN ((uintptr_t)0x57000000)
#define POWER_MASK ((uintptr_t)0xffffff)
#define power_window(h) (find_window((u32)h) != NULL)
#endif
static PowerRecipient power_slots[POWER_SLOTS];
static uintptr_t power_generation;

static uintptr_t power_register(uintptr_t recipient, u32 flags, int setting) {
    if (!recipient || (flags && flags != 2)) return fail(87);
    PowerRecipient item = {.setting = setting};
    if (flags == 2) {
        item.parameters = *(const PowerParameters *)recipient;
        if (!item.parameters.callback) return fail(87);
    } else item.window = recipient;
    enter();
    if (item.window && !power_window(item.window)) {
        leave();
        return fail(1400);
    }
    for (unsigned i = 0; i < POWER_SLOTS; ++i) {
        if (power_slots[i].token) continue;
        item.token = POWER_TOKEN | ((++power_generation << 6) & POWER_MASK) | i;
        power_slots[i] = item;
        leave();
        return item.token;
    }
    leave();
    return fail(8);
}

uintptr_t WIN(RegisterSuspendResumeNotification, 8)
RegisterSuspendResumeNotification(uintptr_t recipient, u32 flags) {
    return power_register(recipient, flags, 0);
}

int WIN(UnregisterSuspendResumeNotification, 4)
UnregisterSuspendResumeNotification(uintptr_t token) {
    enter();
    PowerRecipient *item = &power_slots[token & (POWER_SLOTS - 1)];
    int valid = token && item->token == token;
    if (valid) *item = (PowerRecipient){0};
    leave();
    return valid ? 1 : fail(6);
}

// release_binding already holds the message lock.
static void power_release_window(uintptr_t h) {
    for (unsigned i = 0; i < POWER_SLOTS; ++i)
        if (power_slots[i].window == h) power_slots[i] = (PowerRecipient){0};
}
#ifdef _M_X64
static int power_message(uintptr_t h, u32 m, uintptr_t w) {
    return h == 0xffff && m == 0x218 && (w == 4 || w == 7 || w == 18);
}
static int power_deliver(u32 type, int wide) {
    // Snapshot tokens only. Another callback can revoke a registration
    // and reuse its slot. Never invoke client code under the message lock.
    uintptr_t tokens[POWER_SLOTS];
    enter();
    for (unsigned i = 0; i < POWER_SLOTS; i++) tokens[i] = power_slots[i].token;
    leave();
    for (unsigned i = 0; i < POWER_SLOTS; i++) {
        if (!tokens[i]) continue;
        enter();
        PowerRecipient item = power_slots[i];
        leave();
        if (item.token != tokens[i] || item.setting) continue;
        if (item.window) control_message(item.window, 0x218, type, 0, wide);
        else item.parameters.callback(item.parameters.context, type, NULL);
    }
    return 1;
}
#endif

// anyOS has no source for power settings yet, like for the battery values of
// GetSystemPowerStatus. A registration is valid and reports no change.
uintptr_t WIN(RegisterPowerSettingNotification, 12)
RegisterPowerSettingNotification(uintptr_t recipient, const void *setting, u32 flags) {
    return setting && !(flags & ~1u) ? power_register(recipient, 0, 1) : fail(87);
}
int WIN(UnregisterPowerSettingNotification, 4)
UnregisterPowerSettingNotification(uintptr_t token) { return UnregisterSuspendResumeNotification(token); }
u32 WIN(PowerSettingRegisterNotification, 16)
PowerSettingRegisterNotification(const void *setting, u32 flags, uintptr_t recipient, uintptr_t *out) {
    if (!setting || !out || flags != 2) return 87; // Service handles have no messages here.
    *out = power_register(recipient, flags, 1);
    return *out ? 0 : 8;
}
u32 WIN(PowerSettingUnregisterNotification, 4) PowerSettingUnregisterNotification(uintptr_t token) {
    return UnregisterSuspendResumeNotification(token) ? 0 : 6;
}

#ifdef _M_X64 // The PE32 unit media32 has its own.
#include "power_caps.h"
#endif
