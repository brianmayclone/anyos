// SPDX-License-Identifier: MIT
// The older form of an interface, MIB_IFROW, for GetIfEntry and GetIfTable.
// Included by adapter.c, for both widths. Traffic counters stay zero.
#pragma once
typedef struct {
    uint16_t name[256];
    u32 index, type, mtu, speed, address_length;
    uint8_t address[8];
    u32 admin, status, last_change, counters[12], description_length;
    uint8_t description[256];
} OldInterfaceRow;
typedef struct { u32 count; OldInterfaceRow row[1]; } OldInterfaceTable;
_Static_assert(sizeof(OldInterfaceRow) == 860 && offsetof(OldInterfaceRow, description) == 604 &&
               sizeof(OldInterfaceTable) == 864, "MIB_IFROW");

static void old_interface_row(OldInterfaceRow *row, const Adapter *info, const unsigned char live[24]) {
    for (unsigned i = 0; i < sizeof *row; ++i) ((volatile uint8_t *)row)[i] = 0;
    for (unsigned i = 0; i < 255 && info->name[i]; ++i) row->name[i] = (uint8_t)info->name[i];
    row->index = info->index;
    row->type = info->type;
    row->mtu = 1500;
    row->speed = UINT32_MAX; // unknown
    row->address_length = info->address_length;
    for (unsigned i = 0; i < info->address_length && i < 8; ++i) row->address[i] = info->mac[i];
    row->admin = 1;
    row->status = live[22] ? 5 : 0; // operational or not
    u32 n = 0;
    while (n < 131 && info->description[n]) row->description[n] = (uint8_t)info->description[n], ++n;
    row->description_length = n;
}
u32 WIN(GetIfEntry, 4) GetIfEntry(OldInterfaceRow *row) {
    Adapter info;
    unsigned char live[24];
    if (!row) return 87;
    u32 error = interface_info(&info, live);
    if (error == 2 || (!error && row->index != info.index)) return 13; // ERROR_INVALID_DATA
    if (!error) old_interface_row(row, &info, live);
    return error;
}
u32 WIN(GetIfTable, 12) GetIfTable(OldInterfaceTable *out, u32 *bytes, int sorted) {
    (void)sorted; // One row is always in order.
    Adapter info;
    unsigned char live[24];
    if (!bytes) return 87;
    u32 error = interface_info(&info, live);
    if (error) return error == 2 ? 232 : error; // ERROR_NO_DATA
    const u32 room = *bytes;
    *bytes = sizeof *out;
    if (!out || room < sizeof *out) return 122; // ERROR_INSUFFICIENT_BUFFER
    out->count = 1;
    old_interface_row(out->row, &info, live);
    return 0;
}
