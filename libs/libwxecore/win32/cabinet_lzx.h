// SPDX-License-Identifier: MIT
// CAB LZX, one 32 KiB frame per CFDATA record. The history is already
// present in the bounded folder buffer. It must remain untranslated until
// the last match has been copied. Unlike LZX Delta, CAB has no reference
// data, extended match lengths or chunk-size prefix.
#pragma once

typedef struct {
    const u8 *next, *end;
    u32 word, left;
    int bad;
} LzxBits;

static u32 lzx_bits(LzxBits *b, unsigned n) {
    u32 value = 0;
    while (n) {
        if (!b->left) {
            if (b->end - b->next < 2) {
                b->bad = 1;
                return 0;
            }
            b->word = le16(b->next);
            b->next += 2;
            b->left = 16;
        }
        unsigned take = n < b->left ? n : b->left;
        b->left -= take;
        n -= take;
        value = (value << take) | ((b->word >> b->left) & ((1u << take) - 1));
    }
    return value;
}

// Canonical codes of a given length are consecutive. Store only their
// first code, count and index into the array sorted by (length, symbol).
typedef struct {
    u16 first[17], count[17], start[17];
} LzxTree;

static int lzx_tree(LzxTree *t, u16 *order, const u8 *length, unsigned n, int optional) {
    u16 cursor[17];
    for (unsigned i = 0; i <= 16; ++i)
        t->count[i] = 0;
    for (unsigned i = 0; i < n; ++i) {
        if (length[i] > 16)
            return 0;
        ++t->count[length[i]];
    }
    unsigned code = 0, index = 0;
    for (unsigned len = 1; len <= 16; ++len) {
        code <<= 1;
        if (code + t->count[len] > (1u << len))
            return 0;
        t->first[len] = code;
        t->start[len] = cursor[len] = index;
        code += t->count[len];
        index += t->count[len];
    }
    if (code != 65536 && !(optional && !index))
        return 0;
    for (unsigned i = 0; i < n; ++i)
        if (length[i])
            order[cursor[length[i]]++] = i;
    return 1;
}

static unsigned lzx_symbol(LzxBits *b, const LzxTree *tree, const u16 *order) {
    unsigned code = 0;
    for (unsigned i = 1; i <= 16; ++i) {
        code = code * 2 + lzx_bits(b, 1);
        unsigned delta = code - tree->first[i];
        if (delta < tree->count[i])
            return order[tree->start[i] + delta];
    }
    b->bad = 1;
    return 0;
}

// Each section uses a fresh pretree to describe deltas from the previous
// block's lengths. Runs must stop at the current section's boundary.
static int lzx_lengths(LzxBits *b, u8 *length, unsigned n) {
    LzxTree pre;
    u16 order[20];
    u8 lens[20];
    for (unsigned i = 0; i < 20; ++i)
        lens[i] = lzx_bits(b, 4);
    if (b->bad || !lzx_tree(&pre, order, lens, 20, 0))
        return 0;
    for (unsigned i = 0; i < n;) {
        unsigned symbol = lzx_symbol(b, &pre, order), run = 1, value = 0;
        if (symbol == 17 || symbol == 18)
            run = symbol == 17 ? 4 + lzx_bits(b, 4) : 20 + lzx_bits(b, 5);
        else {
            if (symbol == 19) {
                run = 4 + lzx_bits(b, 1);
                symbol = lzx_symbol(b, &pre, order);
                if (symbol > 16)
                    return 0;
            }
            value = (length[i] + 17 - symbol) % 17;
        }
        if (b->bad || run > n - i)
            return 0;
        while (run--)
            length[i++] = value;
    }
    return 1;
}

enum { LZX_MAIN = 256 + 8 * 50, LZX_LENGTH = 249 };
typedef struct {
    u32 window, symbols, remaining, kind, odd, recent[3], intel;
    LzxTree main_tree, length_tree, align_tree;
    u16 main_order[LZX_MAIN], length_order[LZX_LENGTH], align_order[8];
    u8 main_lens[LZX_MAIN], length_lens[LZX_LENGTH];
} Lzx;

static void lzx_init(Lzx *s, unsigned bits) {
    for (unsigned i = 0; i < sizeof *s; ++i)
        ((u8 *)s)[i] = 0;
    s->window = 1u << bits;
    s->symbols = 256 + 8 * (bits == 21 ? 50 : bits == 20 ? 42 : bits * 2);
    s->recent[0] = s->recent[1] = s->recent[2] = 1;
}

static int lzx_header(Lzx *s, LzxBits *b) {
    s->kind = lzx_bits(b, 3);
    s->remaining = lzx_bits(b, 24);
    if (b->bad || !s->remaining || !s->kind || s->kind > 3)
        return 0;
    if (s->kind == 3) {
        // A stored block discards 1..16 bits even on a word boundary.
        lzx_bits(b, b->left ? b->left : 16);
        if (b->bad || b->end - b->next < 12)
            return 0;
        for (unsigned i = 0; i < 3; ++i) {
            s->recent[i] = le32(b->next);
            b->next += 4;
        }
        s->odd = s->remaining & 1;
        return 1;
    }
    if (s->kind == 2) {
        u8 align[8];
        for (unsigned i = 0; i < 8; ++i)
            align[i] = lzx_bits(b, 3);
        if (b->bad || !lzx_tree(&s->align_tree, s->align_order, align, 8, 1))
            return 0;
    }
    return lzx_lengths(b, s->main_lens, 256) &&
           lzx_lengths(b, s->main_lens + 256, s->symbols - 256) &&
           lzx_tree(&s->main_tree, s->main_order, s->main_lens, s->symbols, 0) &&
           lzx_lengths(b, s->length_lens, LZX_LENGTH) &&
           lzx_tree(&s->length_tree, s->length_order, s->length_lens, LZX_LENGTH, 1);
}

static u32 lzx_distance(Lzx *s, LzxBits *b, unsigned slot) {
    if (slot < 3) {
        u32 value = s->recent[slot];
        s->recent[slot] = s->recent[0];
        return s->recent[0] = value;
    }
    unsigned extra = slot >= 36 ? 17 : slot / 2 - 1;
    u32 base = slot >= 36 ? (slot - 34) << 17 : (2 + (slot & 1)) << extra;
    u32 distance = base - 2;
    if (s->kind == 2 && extra >= 3) {
        distance += lzx_bits(b, extra - 3) << 3;
        distance += lzx_symbol(b, &s->align_tree, s->align_order);
    } else
        distance += lzx_bits(b, extra);
    s->recent[2] = s->recent[1];
    s->recent[1] = s->recent[0];
    return s->recent[0] = distance;
}

static int lzx_frame(Lzx *s, const u8 *data, u32 packed, u8 *out, u32 pos, u32 size) {
    LzxBits b = {data, data + packed, 0, 0, 0};
    if (!pos && lzx_bits(&b, 1))
        s->intel = lzx_bits(&b, 32);
    if (s->intel > INT32_MAX)
        return 0;
    u32 end = pos + size;
    while (pos < end) {
        if (!s->remaining && !lzx_header(s, &b))
            return 0;
        u32 room = end - pos;
        if (room > s->remaining)
            room = s->remaining;
        if (s->kind == 3) {
            if ((u32)(b.end - b.next) < room)
                return 0;
            s->remaining -= room;
            while (room--)
                out[pos++] = *b.next++;
            if (!s->remaining && s->odd) {
                if (b.next == b.end)
                    return 0;
                ++b.next;
            }
            continue;
        }
        unsigned symbol = lzx_symbol(&b, &s->main_tree, s->main_order);
        if (b.bad)
            return 0;
        if (symbol < 256) {
            out[pos++] = symbol;
            --s->remaining;
            continue;
        }
        u32 n = (symbol & 7) + 2;
        if (n == 9)
            n += lzx_symbol(&b, &s->length_tree, s->length_order);
        u32 distance = lzx_distance(s, &b, (symbol - 256) / 8);
        if (b.bad || n > room || !distance || distance > pos || distance > s->window)
            return 0;
        s->remaining -= n;
        while (n--) {
            out[pos] = out[pos - distance];
            ++pos;
        }
    }
    return !b.bad && b.next == b.end;
}

// Undo the call translation of one frame. pos is its place in the folder.
// Only the first 32768 frames of a folder are ever translated.
static void lzx_translate_frame(u8 *out, u32 size, u32 pos, u32 intel) {
    if (!intel || pos >= 1u << 30)
        return;
    for (u32 i = 0; i + 10 < size; ++i) {
        if (out[i] != 0xe8)
            continue;
        int32_t absolute = (int32_t)le32(out + i + 1), here = (int32_t)(pos + i);
        if (absolute >= -here && absolute < (int32_t)intel) {
            u32 rel = absolute >= 0 ? (u32)absolute - here : intel + (u32)absolute;
            for (u32 n = 0; n < 4; ++n)
                out[i + 1 + n] = rel >> (8 * n);
        }
        i += 4;
    }
}
