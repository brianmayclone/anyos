// SPDX-License-Identifier: MIT
// Windows.Storage.Streams: buffers, input streams and the data reader.
#pragma once
#include "async.h"
typedef struct { RtObject base; u32 capacity, length; u8 *data; } RtBuffer;
RtBuffer *rt_buffer(const void *data, u32 length, u32 capacity);
// The bytes of any IBuffer, through IBufferByteAccess.
u32 rt_bytes(void *buffer, u8 **data, u32 *length);
// A stream reads from its source. Zero bytes mean the end.
typedef struct RtSource RtSource;
struct RtSource {
    u32 (*read)(RtSource *, void *, u32, u32 *);
    void (*close)(RtSource *); // releases the source
    void (*stop)(RtSource *);  // breaks a running read, may be NULL
};
u32 rt_stream(RtSource *, int may_block, void **out); // takes the source over
u32 rt_memory_stream(const void *data, u32 length, void **out);
// Reads a stream of any origin to its end, on the calling thread and as part
// of an operation, which may be canceled.
u32 rt_drain(void *stream, RtAsync *, u8 **data, u32 *length);
u32 rt_streams_activation(const u16 *name, u32 length, const RtId *, void **out);
