// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>
typedef uint32_t u32;
typedef uint16_t u16;
typedef uint8_t u8;

enum {
    XML_ELEMENT = 1, XML_ATTRIBUTE = 2, XML_TEXT = 3, XML_CDATA = 4,
    XML_PI = 7, XML_COMMENT = 8, XML_DOCUMENT = 9,
    XML_BYTE_LIMIT = 16 * 1024 * 1024, XML_NODE_LIMIT = 262144, XML_DEPTH_LIMIT = 128
};

typedef struct {
    const u16 *p;
    u32 len;
} XmlSlice;

// In preorder, [index, end) is the node's subtree. Attributes follow
// their owner, separate from the child/sibling chain. Index zero is the
// document and the sentinel for absent nodes.
typedef struct {
    u32 type, parent, first, last, prev, next, attributes, end;
    XmlSlice name, value, raw;
} XmlNode;

typedef struct {
    u32 refs, root, count;
    u32 node_capacity, unit_capacity, decoded_used;
    XmlNode *nodes;
    u16 *source, *decoded;
} XmlTree;

enum { XML_ERROR_LINE_LIMIT = 1024, XML_ERROR_PATH_LIMIT = 260 };
typedef struct {
    u32 code, line, column, offset;
    const u16 *reason;
    u16 source[XML_ERROR_LINE_LIMIT + 1], path[XML_ERROR_PATH_LIMIT];
} XmlError;

enum XmlOutput { XML_OUT_UTF8, XML_OUT_UTF16LE, XML_OUT_UTF16BE };
// COM objects are built with __stdcall as the default for PE32.
enum XmlOutput __cdecl xml_output_encoding(const XmlTree *tree);
int __cdecl xml_equal(XmlSlice a, XmlSlice b);
int __cdecl xml_name_start(u16 c);
int __cdecl xml_name_char(u16 c);
void __cdecl xml_release(XmlTree *tree);
XmlTree *__cdecl xml_splice(XmlTree *tree, u32 parent_index, u32 at, const XmlTree *from,
                    u32 first, int exclusive, u32 *hr);
XmlTree *__cdecl xml_clone_subtree(const XmlTree *tree, u32 index, int deep);
XmlTree *__cdecl xml_parse(const u16 *s, u32 units, int preserve, XmlError *error);
// The encoding in the declaration is not checked against the text.
XmlTree *__cdecl xml_parse_converted(const u16 *s, u32 units, int preserve, XmlError *error);
XmlTree *__cdecl xml_parse_file(const u8 *bytes, u32 n, int preserve, XmlError *error);
