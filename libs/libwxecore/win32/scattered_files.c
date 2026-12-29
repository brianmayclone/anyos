// SPDX-License-Identifier: MIT
// ReadFileScatter and WriteFileGather for PE32 and PE32+: one transfer of a
// file whose memory is a list of pages. Files finish inline, so the whole
// list is done and reported once before the call returns.
#include "dispatcher.h"

typedef union {
    uint64_t whole; // an address is stored in 64 bits by both ABIs
    void *page;
} Segment;
typedef struct {
    uintptr_t status, bytes;
    u32 offset, offset_high;
    uintptr_t event;
} Overlapped;
_Static_assert(sizeof(Segment) == 8, "FILE_SEGMENT_ELEMENT");
_Static_assert(sizeof(Overlapped) == (sizeof(void *) == 4 ? 20 : 32), "OVERLAPPED");
enum { PAGE = 4096 };
#define END_OF_FILE 0xc0000011u // too large for an enum of this ABI

int __stdcall PostQueuedCompletionStatus(DispatchHandle, u32, uintptr_t, uintptr_t);
#ifdef _M_IX86
int __stdcall SetEvent(uintptr_t);
int __stdcall ResetEvent(uintptr_t);
u32 __stdcall GetLastError(void);
#define WxeDescriptor(fd, op, out) wxe_call(0x2a4, fd, op, out, 0)
#define TRANSFER(h, data, n, done, ov, write) \
    (int)wxe_call8((write) ? 0x2ba : 0x2b9, h, U(data), n, U(done), U(ov), 0, 0, 0)
#else
DISPATCH_IMPORT int SetEvent(uintptr_t);
DISPATCH_IMPORT int ResetEvent(uintptr_t);
DISPATCH_IMPORT u32 GetLastError(void);
DISPATCH_IMPORT u32 WxeDescriptor(uintptr_t, u32, uintptr_t);
DISPATCH_IMPORT int WxeReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int WxeWriteFile(uintptr_t, const void *, u32, u32 *, void *);
#define TRANSFER(h, data, n, done, ov, write) \
    ((write) ? WxeWriteFile(h, data, n, done, ov) : WxeReadFile(h, data, n, done, ov))
#endif

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

static int transfer(uintptr_t h, const Segment *list, u32 bytes, Overlapped *ov, int write) {
    if (!ov || !list) return fail(87);
    const uintptr_t event = ov->event & ~(uintptr_t)1;
    if (event && !ResetEvent(event)) return 0;
    const uint64_t start = ov->offset | (uint64_t)ov->offset_high << 32;
    uint64_t status = 0;
    u32 total = 0, error = 0;
    ov->bytes = 0;
    __atomic_store_n(&ov->status, 0x103, __ATOMIC_RELEASE);
    while (total < bytes) {
        // Pages that follow each other in memory go in one piece.
        const u32 first = total / PAGE;
        char *data = list[first].page;
        u32 n = PAGE;
        while (n < bytes - total && list[first + n / PAGE].page == data + n) n += PAGE;
        if (n > bytes - total) n = bytes - total;
        uint64_t record[4] = {0, 0, start + total, 0};
        u32 done = 0;
        if (!TRANSFER(h, data, n, &done, record, write)) {
            error = GetLastError();
            status = record[0] ? record[0] : 0xc000000du;
            break;
        }
        total += done;
        if (done < n) break;
    }
    // The end of the file is an error only if nothing came before it.
    if (total && status == END_OF_FILE) status = error = 0;
    ov->bytes = total;
    __atomic_store_n(&ov->status, (uintptr_t)status, __ATOMIC_RELEASE);
    uint64_t binding[2] = {0};
    if (!error && !(ov->event & 1) && !WxeDescriptor(h, 4, (uintptr_t)binding) && binding[0])
        PostQueuedCompletionStatus((uintptr_t)binding[0], total, (uintptr_t)binding[1], (uintptr_t)ov);
    if (event) SetEvent(event);
    return error ? fail(error) : 1;
}

int WIN(ReadFileScatter, 20) ReadFileScatter(uintptr_t h, const Segment *list, u32 bytes, u32 *reserved, Overlapped *ov) {
    return reserved ? fail(87) : transfer(h, list, bytes, ov, 0);
}
int WIN(WriteFileGather, 20) WriteFileGather(uintptr_t h, const Segment *list, u32 bytes, u32 *reserved, Overlapped *ov) {
    return reserved ? fail(87) : transfer(h, list, bytes, ov, 1);
}
