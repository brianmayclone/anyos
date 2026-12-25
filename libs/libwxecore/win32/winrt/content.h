// SPDX-License-Identifier: MIT
// Bodies of requests and responses: text, buffer, stream and form data.
#pragma once
#include "streams.h"
#include "headers.h"
typedef struct RtPart { struct RtPart *next; void *content; } RtPart;
typedef struct {
    RtObject base;
    RtMap *headers;
    u32 lock, ready, length;
    u8 *data;     // the whole body once ready
    void *stream; // an IInputStream that has not been read
    RtPart *parts;
    char boundary[72]; // form data only
} RtContent;
RtContent *rt_content(const void *data, u32 length);
RtContent *rt_content_from_stream(void *stream); // keeps the stream
// Reads the body of any IHttpContent. The bytes belong to the caller. The
// header lines are left out when lines is NULL.
u32 rt_content_send(void *content, RtAsync *, u8 **data, u32 *length, char **lines);
u32 rt_content_load(RtContent *, RtAsync *); // buffers the body
u32 rt_content_text(RtContent *, void **out); // of a buffered body
u32 rt_content_activation(const u16 *name, u32 length, const RtId *, void **out);
