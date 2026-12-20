// SPDX-License-Identifier: MIT
// Process-local USER32 suspend/resume recipients. WXE accepts power
// broadcasts through its message dispatcher. Native ACPI transitions do
// not yet originate Windows messages.
typedef u32 (*PowerCallback)(void *, u32, void *);
typedef struct { PowerCallback callback; void *context; } PowerParameters;
typedef struct {
    uintptr_t token, window;
    PowerParameters parameters;
} PowerRecipient;
enum { POWER_SLOTS = 64 };
static PowerRecipient power_slots[POWER_SLOTS];
static uintptr_t power_generation;

uintptr_t WIN(RegisterSuspendResumeNotification, 8)
RegisterSuspendResumeNotification(uintptr_t recipient, u32 flags) {
    if (!recipient || (flags && flags != 2)) return fail(87);
    PowerRecipient item = {0};
    if (flags == 2) {
        item.parameters = *(const PowerParameters *)recipient;
        if (!item.parameters.callback) return fail(87);
    } else item.window = recipient;
    enter();
    if (item.window && !binding(item.window)) {
        leave();
        return fail(1400);
    }
    for (unsigned i = 0; i < POWER_SLOTS; ++i) {
        if (power_slots[i].token) continue;
        item.token = 0x574e000000000000ull | (++power_generation << 6) | i;
        power_slots[i] = item;
        leave();
        return item.token;
    }
    leave();
    return fail(8);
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
        if (item.token != tokens[i]) continue;
        if (item.window) control_message(item.window, 0x218, type, 0, wide);
        else item.parameters.callback(item.parameters.context, type, NULL);
    }
    return 1;
}
