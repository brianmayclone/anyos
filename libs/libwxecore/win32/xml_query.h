// SPDX-License-Identifier: MIT
// Look up elements and attributes of a parsed document by their name.
#pragma once
#include "xml_parser.h"
int xml_is(XmlSlice a, const u16 *text);
u32 xml_child(const XmlTree *tree, u32 parent, const u16 *name); // 0 if there is none
XmlSlice xml_attribute(const XmlTree *tree, u32 element, const u16 *name);
int xml_copy(u16 *out, u32 units, XmlSlice s); // with a terminator, 0 if it does not fit
