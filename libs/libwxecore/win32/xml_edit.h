// SPDX-License-Identifier: MIT
// Changes of single nodes. A tree never changes itself: each function returns
// a new one, whose raw text is the old text around the edited part.
#pragma once
#include "xml_parser.h"

int xml_valid_name(XmlSlice name);
// The attribute called `name` below `element`, zero without one.
u32 xml_find_attribute(const XmlTree *tree, u32 element, XmlSlice name);
// Sets or adds an attribute, `*at` tells where it is.
XmlTree *xml_set_attribute(const XmlTree *tree, u32 element, XmlSlice name, XmlSlice value, u32 *at, u32 *hr);
XmlTree *xml_remove_attribute(const XmlTree *tree, u32 attribute, u32 *hr);
// A node without a parent, as node 1 of its own tree.
XmlTree *xml_new_node(u32 type, XmlSlice name, XmlSlice value, u32 *hr);
