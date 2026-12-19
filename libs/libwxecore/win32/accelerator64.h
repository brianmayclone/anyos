// SPDX-License-Identifier: MIT
// Win64 ACCEL is six bytes. The PE resource representation is different
// and remains with the resource loader and existing WM_COMMAND dispatcher.
typedef struct {
    u8 flags, padding;
    uint16_t key, command;
} AccelEntry;
_Static_assert(sizeof(AccelEntry) == 6, "ACCEL layout");
typedef struct {
    uintptr_t id;
    int count;
    AccelEntry entries[];
} AccelTable;
enum { ACCEL_SLOTS = 128 };
static AccelTable *accelerators[ACCEL_SLOTS];
static u32 accelerator_generation;
DISPATCH_IMPORT int WxeTranslateResourceAcceleratorW(uintptr_t, uintptr_t, const WinMessage *);

// Access only while holding the message queue lock. Never retain a table
// pointer across calls into an application procedure.
static AccelTable *lookup_accelerator(uintptr_t id) {
    AccelTable *table = accelerators[id % ACCEL_SLOTS];
    return table && table->id == id ? table : NULL;
}

uintptr_t WIN(CreateAcceleratorTableW, 8) CreateAcceleratorTableW(const AccelEntry *entries, int count) {
    if (!entries || count < 1 || count > 32767)
        return fail(87);
    size_t bytes = (size_t)count * sizeof *entries;
    AccelTable *table = malloc(sizeof *table + bytes);
    if (!table)
        return fail(8);
    table->count = count;
    __builtin_memcpy(table->entries, entries, bytes);
    enter();
    for (unsigned i = 0; i < ACCEL_SLOTS; ++i) {
        if (accelerators[i])
            continue;
        uintptr_t id = 0x6a000000u | ((++accelerator_generation & 0x1ffffu) << 7) | i;
        table->id = id;
        accelerators[i] = table;
        leave();
        return id;
    }
    leave();
    free(table);
    return fail(8);
}

int WIN(CopyAcceleratorTableW, 12) CopyAcceleratorTableW(uintptr_t id, AccelEntry *out, int capacity) {
    if (out && capacity < 0)
        return fail(87);
    enter();
    AccelTable *table = lookup_accelerator(id);
    if (!table) {
        leave();
        return fail(6);
    }
    int count = out && capacity < table->count ? capacity : table->count;
    if (out)
        __builtin_memcpy(out, table->entries, count * sizeof *out);
    leave();
    return count;
}

int WIN(DestroyAcceleratorTable, 4) DestroyAcceleratorTable(uintptr_t id) {
    enter();
    AccelTable *table = lookup_accelerator(id);
    if (table)
        accelerators[id % ACCEL_SLOTS] = NULL;
    leave();
    if (!table)
        return fail(6);
    free(table);
    return 1;
}

int WIN(TranslateAcceleratorW, 12)
TranslateAcceleratorW(uintptr_t h, uintptr_t id, const WinMessage *msg) {
    if (!h || !id || !msg)
        return 0;
    if ((id & ~(uintptr_t)0xffffff) != 0x6a000000u)
        return WxeTranslateResourceAcceleratorW(h, id, msg);
    int vk = msg->msg == 0x100 || msg->msg == 0x104; // WM_KEYDOWN or WM_SYSKEYDOWN
    if (!vk && msg->msg != 0x102 && msg->msg != 0x106)
        return 0;
    unsigned modifiers = (GetKeyState(0x10) < 0 ? 4 : 0) |
                         (GetKeyState(0x11) < 0 ? 8 : 0) |
                         (GetKeyState(0x12) < 0 ? 16 : 0);
    u32 command = 0;
    enter();
    AccelTable *table = lookup_accelerator(id);
    if (table) {
        for (int i = 0; i < table->count; ++i) {
            AccelEntry entry = table->entries[i];
            unsigned mask = vk ? 0x1c : 0x10;
            if ((entry.flags & 1) == vk && entry.key == msg->w &&
                (entry.flags & mask) == (modifiers & mask)) {
                command = 0x10000u | entry.command;
                break;
            }
        }
    }
    leave();
    if (!command || !IsWindow(h))
        return 0;
    SendMessageW(h, 0x111, command, 0);
    return 1;
}
