// SPDX-License-Identifier: MIT
// What happens after a service ended with an error, and other settings that
// Windows keeps next to the service. services.exe acts on them.
#pragma once
enum { DELAYED_START = 3, FAILURE_ACTIONS = 2, FAILURE_FLAG = 4, MAX_ACTIONS = 64 };
typedef uint8_t u8;
typedef struct { u32 kind, delay; } Action; // none, restart, reboot, command
typedef struct {
    u32 reset;
    const u16 *reboot, *command;
    u32 count;
    const Action *actions;
} FailureActions;
// The value FailureActions, the 32-bit structure with the actions behind it.
typedef struct { u32 reset, reboot, command, count, offset; } StoredActions;

static long set_or_delete(Handle key, const u16 *label, const u16 *text) {
    if (!text) return 0; // stays as it is
    if (*text) return text_value(key, label, 1, text);
    long err = RegDeleteValueW(key, label);
    return err == 2 ? 0 : err;
}
static u32 change_actions(Handle h, Handle key, const FailureActions *f) {
    if ((f->reboot && length(f->reboot, MAX_CONFIG / 4) == MAX_CONFIG / 4) ||
        (f->command && length(f->command, MAX_CONFIG / 4) == MAX_CONFIG / 4))
        return INVALID;
    long err = 0;
    if (f->actions) {
        struct { StoredActions head; Action list[MAX_ACTIONS]; } store = {{f->reset, 0, 0, f->count, sizeof store.head}, {{0}}};
        if (f->count > MAX_ACTIONS) return INVALID;
        for (u32 i = 0; i < f->count; ++i) {
            store.list[i] = f->actions[i];
            if (store.list[i].kind > 3) return INVALID;
            // Who may not start the service cannot have it started either.
            if (store.list[i].kind == 1 && !lookup(h, SERVICE, 0x10, NULL)) return DENIED;
        }
        if (f->count)
            err = RegSetValueExW(key, L"FailureActions", 0, 3, &store, sizeof store.head + f->count * sizeof *store.list);
        else if ((err = RegDeleteValueW(key, L"FailureActions")) == 2)
            err = 0;
    }
    if (!err) err = set_or_delete(key, L"RebootMessage", f->reboot);
    if (!err) err = set_or_delete(key, L"FailureCommand", f->command);
    return (u32)err;
}
static int change_recovery(Handle h, const u16 *name, u32 level, const void *input) {
    Handle key;
    if (!input) return fail(INVALID);
    if (!open_key(name, 3, &key)) return 0;
    const u32 on = level == FAILURE_ACTIONS ? 0 : *(const u32 *)input != 0;
    u32 err = level == FAILURE_ACTIONS ? change_actions(h, key, input)
              : (u32)dword(key, level == DELAYED_START ? L"DelayedAutostart" : L"FailureActionsOnNonCrashFailures", on);
    RegCloseKey(key);
    return err ? fail(err) : 1;
}

// The answer is laid out for OUT in a buffer of its own.
static u32 actions_reply(Handle key, u8 *storage, u8 *out, u32 *size) {
    FailureActions *f = (void *)storage;
    struct { StoredActions head; Action list[MAX_ACTIONS]; } stored;
    u32 kind, bytes = sizeof stored;
    long err = RegQueryValueExW(key, L"FailureActions", NULL, &kind, &stored, &bytes);
    *size = sizeof *f;
    __builtin_memset(f, 0, sizeof *f);
    if (err && err != 2) return (u32)err;
    if (!err) {
        if (kind != 3 || bytes < sizeof stored.head || stored.head.count > MAX_ACTIONS || stored.head.offset != sizeof stored.head ||
            bytes < sizeof stored.head + stored.head.count * sizeof *stored.list)
            return BAD_DATA;
        f->reset = stored.head.reset, f->count = stored.head.count;
        u32 used = f->count * sizeof *stored.list;
        __builtin_memcpy(storage + *size, stored.list, used);
        if (used) f->actions = (const Action *)(out + *size);
        *size += used;
    }
    static const u16 *const labels[] = {L"RebootMessage", L"FailureCommand"};
    for (u32 i = 0; i < 2; ++i) {
        u16 *text;
        const u32 at = *size;
        if (!config_text(key, labels[i], (u16 *)storage, size, &text, 0)) return GetLastError();
        if (text) *(i ? &f->command : &f->reboot) = (const u16 *)(out + at);
    }
    return 0;
}
static int query_recovery(const u16 *name, u32 level, void *out, u32 cap, u32 *need) {
    Handle key, heap = GetProcessHeap();
    if (!need) return fail(INVALID);
    if (!service_key(name, &key)) return 0;
    u8 *storage = HeapAlloc(heap, 8, MAX_CONFIG);
    u32 size = 4, err = storage ? 0 : 8;
    if (!err && level == FAILURE_ACTIONS) err = actions_reply(key, storage, out, &size);
    else if (!err && !number(key, level == DELAYED_START ? L"DelayedAutostart" : L"FailureActionsOnNonCrashFailures", (u32 *)storage))
        *(u32 *)storage = 0; // not set
    RegCloseKey(key);
    if (!err) {
        *need = size;
        if (cap < size) err = SMALL;
        else if (!out) err = INVALID;
        else __builtin_memcpy(out, storage, size);
    }
    if (storage) HeapFree(heap, 0, storage);
    return err ? fail(err) : 1;
}
