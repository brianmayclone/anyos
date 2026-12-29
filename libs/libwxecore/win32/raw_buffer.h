// SPDX-License-Identifier: MIT
// GetRawInputBuffer takes all waiting WM_INPUT packets of the thread at once.
// Included by messages.c after the native poll. The packets have the layout of
// Win64 on both ABIs, as WOW64 hands them out: wide handles, 8 byte steps.
typedef struct {
    u32 type, size;
    uint64_t device, param;
    u32 data[6];
} RawPacket;
enum { PACKET_HEADER = 24 };
_Static_assert(offsetof(RawPacket, data) == PACKET_HEADER && sizeof(RawPacket) == 48, "RAWINPUT for 64 bits");

u32 WIN(GetRawInputBuffer, 12) GetRawInputBuffer(void *out, u32 *bytes, u32 header) {
    if (!bytes || header != RAW_HEADER) return fail(87), UINT32_MAX;
    if (!ensure_queue()) return UINT32_MAX;
    for (unsigned i = 0; i < LIMIT && poll_native(0, 0) == POLL_STAGED; ++i) {}
    const u32 room = *bytes, tid = me();
    u32 used = 0, n = 0, error = 0;
    enter();
    for (u32 i = 0; i < count;) {
        const Message *m = queue + i;
        const RawSlot *slot = m->tid == tid && m->category == 0x400 ? raw_slot(m->data.l) : NULL;
        if (!slot) {
            ++i;
            continue;
        }
        RawPacket packet = {.type = slot->input.type, .device = slot->input.device, .param = slot->input.param};
        packet.size = PACKET_HEADER + slot->input.size - RAW_HEADER;
        __builtin_memcpy(packet.data, &slot->input.mouse, sizeof packet.data);
        if (!out) {
            used = packet.size; // of the first packet
            break;
        }
        if (room - used < packet.size) {
            if (!n) error = 122, used = packet.size;
            break;
        }
        __builtin_memcpy((char *)out + used, &packet, packet.size);
        used += (packet.size + 7) & ~7u;
        ++n;
        raw_slots[m->data.l & 1023] = (RawSlot){0};
        remove_event(i);
        if (used >= room) break;
    }
    leave();
    if (!out || error) *bytes = used;
    return error ? fail(error), UINT32_MAX : n;
}
