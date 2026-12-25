// SPDX-License-Identifier: MIT
// The properties of propkey.h that propsys.dll knows.
#pragma once
#include "dispatcher.h"
#include "propvariant.h"

typedef struct {
    u32 format[4], id;
} PropertyKey;
typedef struct {
    const u16 *name;
    PropertyKey key;
    u16 type;           // of its value
    const u16 *display; // NULL for a property that no program shows
} Property;

enum { PROPERTY_COUNT = 26, VT_UI8 = 21 };
extern const Property wxe_properties[PROPERTY_COUNT];
// The index, or PROPERTY_COUNT for an unknown one.
u32 wxe_property_by_key(const PropertyKey *key);
u32 wxe_property_by_name(const u16 *name);
// A copy for the caller, who frees it with CoTaskMemFree.
u32 wxe_property_text(const u16 *text, u16 **copy);
