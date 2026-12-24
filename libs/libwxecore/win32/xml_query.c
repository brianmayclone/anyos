// SPDX-License-Identifier: MIT
#include "xml_query.h"
int xml_is(XmlSlice a, const u16 *text) {
    u32 i = 0;
    while (i < a.len && text[i] && a.p[i] == text[i]) ++i;
    return i == a.len && !text[i];
}
u32 xml_child(const XmlTree *tree, u32 parent, const u16 *name) {
    for (u32 i = tree->nodes[parent].first; i; i = tree->nodes[i].next)
        if (tree->nodes[i].type == XML_ELEMENT && xml_is(tree->nodes[i].name, name))
            return i;
    return 0;
}
XmlSlice xml_attribute(const XmlTree *tree, u32 element, const u16 *name) {
    // They follow their element.
    for (u32 i = element + 1; i <= element + tree->nodes[element].attributes; ++i)
        if (xml_is(tree->nodes[i].name, name))
            return tree->nodes[i].value;
    return (XmlSlice){NULL, 0};
}
int xml_copy(u16 *out, u32 units, XmlSlice s) {
    if (s.len >= units)
        return 0;
    for (u32 i = 0; i < s.len; ++i) out[i] = s.p[i];
    out[s.len] = 0;
    return 1;
}
