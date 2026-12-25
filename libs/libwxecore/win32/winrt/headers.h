// SPDX-License-Identifier: MIT
// String maps: the header collections of a request, a response and a content,
// the properties of a request, and the media type of a content.
#pragma once
#include "object.h"
typedef struct { void *key, *value; } RtEntry; // strings; value may be an object
typedef struct { RtObject base; u32 lock, count, room, version; RtEntry *entries; } RtMap;
typedef enum { MAP_REQUEST, MAP_RESPONSE, MAP_CONTENT, MAP_OBJECTS } RtMapKind;
RtMap *rt_map(RtMapKind);
// The map behind an interface pointer of this module, or NULL.
RtMap *rt_map_of(void *object, RtMapKind);
u32 rt_map_append(RtMap *, void *name, void *value); // joins values of one name
u32 rt_map_put(RtMap *, const char *name, const char *value, u32 length); // joins too
u32 rt_map_get(RtMap *, const char *name, void **value); // a string, empty when missing
u32 rt_map_wire(RtMap *, char **lines, u32 *length); // "Name: value\r\n", malloc
u32 rt_map_merge(RtMap *to, RtMap *from); // adds the names that are missing
int rt_content_name(const char *name, u32 length); // belongs to a content
u32 rt_headers_activation(const u16 *name, u32 length, const RtId *, void **out);
