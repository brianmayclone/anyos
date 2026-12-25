// SPDX-License-Identifier: MIT
// HttpMethod, HttpRequestMessage and HttpResponseMessage.
#pragma once
#include "content.h"
typedef struct { RtObject base; void *content, *method, *uri; RtMap *headers, *properties; } RtRequest;
typedef struct {
    RtObject base;
    void *content, *request, *reason;
    RtMap *headers;
    u32 status, source, version;
} RtResponse;
enum { RT_FROM_NETWORK = 2, RT_HTTP11 = 2 };
RtRequest *rt_request(const char *method, void *uri, void *content);
RtRequest *rt_request_of(void *message); // NULL for an object of another kind
RtResponse *rt_response(u32 status);
RtResponse *rt_response_of(void *message);
u32 rt_method_text(void *method, void **out);
u32 rt_message_activation(const u16 *name, u32 length, const RtId *, void **out);
