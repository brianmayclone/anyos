// SPDX-License-Identifier: MIT
// Plain text projection of ANSI/Unicode RTF for RichEdit. Formatting, embedded
// objects and field instructions are never executed. Preserve field results.
#pragma once
#include <stdint.h>
#include <stddef.h>
#include "codepages.h"

static int rtf_hex(unsigned c) {
    if (c >= '0' && c <= '9') return c - '0';
    c |= 32;
    return c >= 'a' && c <= 'f' ? (int)c - 'a' + 10 : -1;
}

static const uint16_t *rtf_table(uint32_t number) {
    const CodePage *page = wxe_code_page(number);
    return page && page->table >= 0 ? wxe_upper_halves[page->table] : NULL;
}

static int rtf_token(const uint8_t *start, size_t len, const char *key) {
    size_t i = 0;
    while (i < len && key[i] && start[i] == key[i]) i++;
    return i == len && !key[i];
}

// Return UTF-16 units or -1. Never publish partial text on a malformed stream.
static int rtf_text(const uint8_t *src, size_t size, uint16_t *out, size_t capacity) {
    struct Group { int hidden, uc; const uint16_t *table; } group = {0, 1, rtf_table(1252)}, stack[64];
    if (!group.table) return -1;
    size_t i = 0, used = 0, depth = 0;
    unsigned fallback = 0;
    if (size < 7 || !rtf_token(src, 6, "{\\rtf1")) return -1;
    while (i < size) {
        unsigned c = src[i++];
        if (c == '\r' || c == '\n') continue;
        if (c == '{') {
            if (depth == 64) return -1;
            stack[depth++] = group;
            fallback = 0;
            continue;
        }
        if (!depth || !c) return -1;
        if (c == '}') {
            group = stack[--depth];
            fallback = 0;
            if (!depth) {
                while (i < size) {
                    unsigned tail = src[i++];
                    if (tail && tail != '\n' && tail != '\r' && tail != ' ') return -1;
                }
                return (int)used;
            }
            continue;
        }
        if (c != '\\') {
            if (c >= 128) c = group.table[c - 128];
        } else {
            if (i == size) return -1;
            c = src[i++];
            if (c == '*') { group.hidden = 1; continue; }
            if (c == '\'') {
                if (size - i < 2) return -1;
                int a = rtf_hex(src[i]), b = rtf_hex(src[i + 1]);
                if (a < 0 || b < 0) return -1;
                c = 16 * a + b;
                if (c >= 128) c = group.table[c - 128];
                i += 2;
            } else if (c == '~') c = 0xa0;
            else if (c == '_') c = 0x2011;
            else if (c == '-') c = 0xad;
            else if ((c | 32) >= 'a' && (c | 32) <= 'z') {
                size_t start = i - 1;
                while (i < size && (src[i] | 32) >= 'a' && (src[i] | 32) <= 'z') i++;
                size_t len = i - start;
                int negative = i < size && src[i] == '-';
                if (negative) ++i;
                // Metadata such as list IDs can span the signed 32-bit range.
                // Accumulate one more digit before checking either endpoint.
                int64_t value = 0;
                size_t digits = i;
                while (i < size && src[i] >= '0' && src[i] <= '9') {
                    value = 10 * value + src[i++] - '0';
                    if (value > (int64_t)INT32_MAX + negative) return -1;
                }
                int has_value = digits != i;
                if (negative) value = -value;
                if (i < size && src[i] == ' ') i++;
#define WORD(k) rtf_token(src + start, len, k)
                if (WORD("bin")) {
                    if (!has_value || value < 0 || (size_t)value > size - i) return -1;
                    i += value;
                    continue;
                }
                if (group.hidden) continue;
                if (WORD("fonttbl") || WORD("colortbl") || WORD("stylesheet") ||
                    WORD("info") || WORD("fldinst") || WORD("object") ||
                    WORD("pict") || WORD("filetbl") || WORD("generator")) {
                    group.hidden = 1;
                    continue;
                }
                if (WORD("ansicpg")) {
                    if (!has_value || value <= 0) return -1;
                    group.table = rtf_table((uint32_t)value);
                    if (!group.table) return -1;
                    continue;
                }
                if (WORD("uc")) {
                    if (!has_value || value < 0 || value > 255) return -1;
                    group.uc = value;
                    continue;
                }
                if (WORD("u")) {
                    if (!has_value || value < -32768 || value > 65535 || !value || used == capacity)
                        return -1;
                    out[used++] = (uint16_t)value;
                    fallback = group.uc;
                    continue;
                }
                if (WORD("par") || WORD("line") || WORD("row")) c = '\n';
                else if (WORD("tab") || WORD("cell")) c = '\t';
                else if (WORD("lquote")) c = 0x2018;
                else if (WORD("rquote")) c = 0x2019;
                else if (WORD("ldblquote")) c = 0x201c;
                else if (WORD("rdblquote")) c = 0x201d;
                else if (WORD("endash")) c = 0x2013;
                else if (WORD("emdash")) c = 0x2014;
                else if (WORD("bullet")) c = 0x2022;
                else continue;
#undef WORD
            } else if (c != '\\' && c != '{' && c != '}') continue;
        }
        if (group.hidden) continue;
        if (fallback) { --fallback; continue; }
        if (!c || used == capacity) return -1;
        out[used++] = (uint16_t)c;
    }
    return -1;
}
