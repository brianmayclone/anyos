// SPDX-License-Identifier: MIT
// The table of TCP connections with their processes, for both ABIs. Programs
// use it to see which local program has connected to them.
#include "dispatcher.h"
#include <stddef.h>
#ifdef _M_IX86
#define WxeNetworkInfo(cmd, out, bytes) wxe_call(0x2ae, cmd, U(out), bytes, 0)
#else
DISPATCH_IMPORT u32 WxeNetworkInfo(u32, void *, uintptr_t);
#endif
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);

enum { TCP_TABLE = 0x100, LISTEN = 2, INET = 2, INET6 = 23 };
typedef struct {
    u32 state, process, version;
    u16 local_port, remote_port; // network order
    u32 local[4], remote[4];
} Row; // as in kernel/src/syscall/windows/net.rs
_Static_assert(sizeof(Row) == 48, "kernel row");

static u32 swap(u32 v) { return __builtin_bswap32(v); }
// By local address and port, then by the remote ones
static int after(const Row *a, const Row *b) {
    u32 x[10], y[10];
    for (unsigned i = 0; i < 4; ++i) {
        x[i] = swap(a->local[i]), y[i] = swap(b->local[i]);
        x[i + 5] = swap(a->remote[i]), y[i + 5] = swap(b->remote[i]);
    }
    x[4] = swap(a->local_port), y[4] = swap(b->local_port);
    x[9] = swap(a->remote_port), y[9] = swap(b->remote_port);
    for (unsigned i = 0; i < 10; ++i)
        if (x[i] != y[i]) return x[i] > y[i];
    return 0;
}
static u32 *put(u32 *out, const Row *row, u32 family, int owner) {
    if (family == INET) {
        *out++ = row->state;
        *out++ = row->local[0], *out++ = row->local_port;
        *out++ = row->remote[0], *out++ = row->remote_port;
    } else {
        for (unsigned i = 0; i < 4; ++i) *out++ = row->local[i];
        *out++ = 0, *out++ = row->local_port; // scope
        for (unsigned i = 0; i < 4; ++i) *out++ = row->remote[i];
        *out++ = 0, *out++ = row->remote_port;
        *out++ = row->state;
    }
    if (owner) *out++ = row->process;
    return out;
}

// kind: a TCP_TABLE_CLASS. The classes with modules are not available.
u32 WIN(GetExtendedTcpTable, 24)
GetExtendedTcpTable(u32 *table, u32 *size, int order, u32 family, u32 kind, u32 reserved) {
    if (!size || reserved || (family != INET && family != INET6) || kind > 8 || (family == INET6 && kind < 3)) return 87;
    if (kind > 5) return 50;
    uintptr_t heap = GetProcessHeap();
    Row *rows = NULL;
    u32 count = 32, room;
    do { // Connections may appear between two calls.
        if (rows) HeapFree(heap, 0, rows);
        room = count + 16;
        rows = HeapAlloc(heap, 0, room * sizeof *rows);
        if (!rows) return 8;
        count = WxeNetworkInfo(TCP_TABLE, rows, room * sizeof *rows);
        if (count == UINT32_MAX) {
            HeapFree(heap, 0, rows);
            return 5;
        }
    } while (count > room);
    int owner = kind >= 3;
    u32 wanted = kind % 3, used = 0;
    for (u32 i = 0; i < count; ++i) {
        Row row = rows[i];
        if (row.version != (family == INET ? 4 : 6)) continue;
        if (wanted != 2 && (row.state == LISTEN) != (wanted == 0)) continue;
        u32 at = used++;
        if (order)
            for (; at && after(rows + at - 1, &row); --at) rows[at] = rows[at - 1];
        rows[at] = row;
    }
    u32 need = 4 + used * ((family == INET ? 20 : 52) + (owner ? 4 : 0));
    u32 status = !table || *size < need ? 122 : 0;
    *size = need;
    if (!status) {
        u32 *out = table;
        *out++ = used;
        for (u32 i = 0; i < used; ++i) out = put(out, rows + i, family, owner);
    }
    HeapFree(heap, 0, rows);
    return status;
}
u32 WIN(GetTcpTable, 12) GetTcpTable(u32 *table, u32 *size, int order) {
    return GetExtendedTcpTable(table, size, order, INET, 2, 0);
}
