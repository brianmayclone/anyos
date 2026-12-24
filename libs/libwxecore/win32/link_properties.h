// SPDX-License-Identifier: MIT
// Properties of a shortcut, such as the identity of its application for the
// taskbar. They are kept the way the file stores them (MS-PROPSTORE).
#pragma once
#include <stdint.h>

typedef struct { uint8_t bytes[16]; } LinkGuid;
typedef struct { LinkGuid format; uint32_t id; } LinkKey; // PROPERTYKEY
typedef struct { // PROPVARIANT
    uint16_t type, reserved[3];
    union { uint64_t number; void *pointer; };
#ifdef _WIN64
    uint64_t extra;
#endif
} LinkVariant;
typedef struct LinkProperty LinkProperty;
typedef struct { LinkProperty *first; uint32_t bytes; } LinkProperties;

#define LINK_PROPERTY_BLOCK 0xa0000009u
enum { LINK_PROPERTY_BYTES = 16384 };

uint32_t link_properties_count(const LinkProperties *list);
uint32_t link_properties_at(const LinkProperties *list, uint32_t index, LinkKey *key);
uint32_t link_properties_get(const LinkProperties *list, const LinkKey *key, LinkVariant *value);
// VT_EMPTY removes the property.
uint32_t link_properties_set(LinkProperties *list, const LinkKey *key, const LinkVariant *value);
void link_properties_clear(LinkProperties *list);
// Writes the complete block, at most LINK_PROPERTY_BYTES, and nothing for an
// empty list. Returns the end.
uint8_t *link_properties_write(const LinkProperties *list, uint8_t *out);
// Takes the content of a block. Damaged data ends the list.
void link_properties_read(LinkProperties *list, const uint8_t *data, uint32_t size);
