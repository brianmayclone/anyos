// SPDX-License-Identifier: MIT
// Included by messages.c under _M_IX86. Only native foreground events
// enter this path. Posted messages are never interpreted as device data.
typedef struct {
    u16 page, usage;
    u32 flags, target;
} RawDevice;
typedef struct {
    u32 type, size, device, param;
    union {
        struct { u32 flags, buttons, state; int x, y; u32 extra; } mouse;
        struct { u16 scan, flags, reserved, vk; u32 message, extra; } key;
    };
} RawInput;
_Static_assert(sizeof(RawDevice) == 12 && sizeof(RawInput) == 40, "PE32 raw input ABI");

static RawDevice registration[2];
typedef struct {
    u32 token, tid, target, removed;
    RawInput input;
} RawSlot;
static RawSlot raw_slots[1024];
static u32 raw_serial;

int WIN(RegisterRawInputDevices, 12) RegisterRawInputDevices(const RawDevice *devices, u32 n, u32 size) {
    if (!devices || !n || n > 256 || size != sizeof(RawDevice))
        return fail(87);
    enter();
    RawDevice next[2] = {registration[0], registration[1]};
    for (u32 i = 0; i < n; ++i) {
        RawDevice d = devices[i];
        if (!d.page || !d.usage || ((d.flags & 1) && d.target) ||
            ((d.flags & (0x100 | 0x1000)) && !d.target)) {
            leave();
            return fail(87);
        }
        // No system-wide hooks, device notifications or legacy suppression.
        if (d.page != 1 || (d.usage != 2 && d.usage != 6) || (d.flags & ~1u)) {
            leave();
            return fail(50);
        }
        if (d.target && !find_window(d.target)) {
            leave();
            return fail(1400);
        }
        next[d.usage == 6] = d.flags ? (RawDevice){0} : d;
    }
    registration[0] = next[0];
    registration[1] = next[1];
    leave();
    return 1;
}

u32 WIN(GetRegisteredRawInputDevices, 12) GetRegisteredRawInputDevices(RawDevice *out, u32 *count, u32 size) {
    if (!count || size != sizeof(RawDevice)) {
        fail(87);
        return UINT32_MAX;
    }
    RawDevice devices[2];
    u32 n = 0;
    enter();
    for (unsigned i = 0; i < 2; ++i)
        if (registration[i].usage)
            devices[n++] = registration[i];
    leave();
    if (!out || *count < n) {
        *count = n;
        if (!out)
            return 0;
        fail(122);
        return UINT32_MAX;
    }
    __builtin_memcpy(out, devices, n * sizeof(RawDevice));
    *count = n;
    return n;
}

static RawSlot *raw_slot(u32 token) {
    RawSlot *s = &raw_slots[token & 1023];
    return token && s->token == token && s->tid == me() ? s : NULL;
}
u32 WIN(GetRawInputData, 20) GetRawInputData(u32 token, u32 cmd, void *out, u32 *count, u32 header) {
    if (!count || header != 16 || (cmd != 0x10000003 && cmd != 0x10000005)) {
        fail(87);
        return UINT32_MAX;
    }
    enter();
    RawSlot *slot = raw_slot(token);
    if (!slot) {
        leave();
        fail(6);
        return UINT32_MAX;
    }
    RawInput input = slot->input;
    leave();
    u32 n = cmd == 0x10000005 ? 16 : input.size;
    if (!out || *count < n) {
        *count = n;
        if (!out)
            return 0;
        fail(122);
        return UINT32_MAX;
    }
    __builtin_memcpy(out, &input, n);
    *count = n;
    return n;
}

void wxe_finish_input(u32 h, u32 token) {
    enter();
    RawSlot *s = raw_slot(token);
    if (s && s->target == h && s->removed)
        *s = (RawSlot){0};
    leave();
}
static void raw_destroy(u32 h) {
    for (unsigned i = 0; i < 2; ++i)
        if (registration[i].target == h)
            registration[i] = (RawDevice){0};
    for (unsigned i = 0; i < 1024; ++i)
        if (raw_slots[i].target == h)
            raw_slots[i] = (RawSlot){0};
}

// Called with the queue lock held. Reserve a slot only for WM_INPUT, and
// retire a previously consumed packet if DefWindowProc was not called.
static void raw_removed(u32 token) {
    RawSlot *s = raw_slot(token);
    if (s) {
        for (unsigned i = 0; i < 1024; ++i)
            if (raw_slots[i].tid == me() && raw_slots[i].removed)
                raw_slots[i] = (RawSlot){0};
        s->removed = 1;
    }
}
static void raw_event(u32 h, u32 msg, u32 w, u32 l) {
    int key = msg == 0x100 || msg == 0x101;
    if (!key && (msg < 0x200 || msg > 0x205 || msg == 0x203))
        return;
    RawDevice reg = registration[key];
    Owner *source = find_window(h);
    Owner *target = reg.target ? find_window(reg.target) : source;
    if (!source || !target || !reg.usage || count + reserved + 2 > LIMIT)
        return;
    RawInput input = {.type = key, .size = key ? 32 : 40, .device = key ? 2 : 1};
    if (key) {
        // anyUI reports virtual keys. A zero MakeCode denotes no scan code.
        input.key.vk = w;
        input.key.message = msg;
        input.key.flags = msg == 0x101;
    } else {
        static const u32 button[] = {0, 1, 2, 0, 4, 8};
        input.mouse.buttons = button[msg - 0x200];
        if (source->have_pointer) {
            input.mouse.x = (int16_t)l - (int16_t)source->last_pointer;
            input.mouse.y = (int16_t)(l >> 16) - (int16_t)(source->last_pointer >> 16);
        }
        source->last_pointer = l;
        source->have_pointer = 1;
    }
    for (u32 i = 0; i < 1024; ++i) {
        u32 token = 0x70000000 | (++raw_serial & 0x0fffffff);
        RawSlot *s = &raw_slots[token & 1023];
        if (s->token)
            continue;
        *s = (RawSlot){.token = token, .tid = target->tid, .target = target->h, .input = input};
        queue[count++] = (Message){.tid = target->tid, .category = 0x400,
            .data = {.h = target->h, .msg = 0xff, .l = token, .ticks = GetTickCount()}};
        return;
    }
}
