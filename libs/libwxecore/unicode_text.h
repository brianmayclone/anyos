// SPDX-License-Identifier: MIT
// Unicode text analysis without any system dependency: the bidirectional
// algorithm (UAX #9), line breaking (UAX #14) and script lookup. The caller
// provides one record per code point; nothing is allocated here.
#include "unicode_text.inc"
typedef struct {
    uint32_t cp;
    unsigned link, match; // isolates and brackets; UINT32_MAX when absent
    unsigned order;       // positions of the isolating run sequence in progress
    uint8_t script, line, original, bidi, embedding, level, removed, visited;
} UnicodeChar;

static const UnicodeRange *unicode_lookup(uint32_t cp) {
    unsigned lo = 0, hi = sizeof unicode_ranges / sizeof *unicode_ranges;
    while (hi - lo > 1) {
        unsigned mid = lo + (hi - lo) / 2;
        if (unicode_ranges[mid].first <= cp) lo = mid;
        else hi = mid;
    }
    return unicode_ranges + lo;
}
static void unicode_classify(UnicodeChar *c, uint32_t cp) {
    const UnicodeRange *r = unicode_lookup(cp);
    c->cp = cp;
    c->script = r->script;
    c->line = r->line == LB_H2 && (cp - 0xac00) % 28 ? LB_H3 : r->line;
    c->original = r->bidi;
}
// 1 opening, 2 closing. The key identifies the pair.
static int unicode_bracket(uint32_t cp, uint32_t *key) {
    if (cp == 0x2329) cp = 0x3008; // canonical equivalents
    if (cp == 0x232a) cp = 0x3009;
    if (cp > 0xffff) return 0;
    for (unsigned i = 0; i < sizeof unicode_brackets / sizeof *unicode_brackets; i++) {
        *key = unicode_brackets[i][0];
        if (cp == unicode_brackets[i][0]) return 1;
        if (cp == unicode_brackets[i][1]) return 2;
    }
    return 0;
}

static int bidi_isolate(unsigned c) { return c == BC_LRI || c == BC_RLI || c == BC_FSI; }
static int bidi_neutral(unsigned c) {
    return c == BC_B || c == BC_S || c == BC_WS || c == BC_ON || c == BC_PDI || bidi_isolate(c);
}
// Numbers count as right-to-left for neutrals and brackets.
static unsigned bidi_strong(unsigned c) {
    return c == BC_L ? BC_L : c == BC_R || c == BC_AL || c == BC_EN || c == BC_AN ? BC_R : BC_ON;
}
// Rules P2 and P3: 0, 1 or -1 without a strong character.
static int bidi_first_strong(const UnicodeChar *t, unsigned from, unsigned to) {
    for (unsigned i = from; i < to; i++) {
        unsigned c = t[i].original;
        if (c == BC_L) return 0;
        if (c == BC_R || c == BC_AL) return 1;
        if (bidi_isolate(c)) {
            if (t[i].match == UINT32_MAX || t[i].match >= to) return -1;
            i = t[i].match;
        }
    }
    return -1;
}
static void bidi_sequence(UnicodeChar *t, unsigned count, unsigned sos, unsigned eos) {
#define SEQ(i) t[t[i].order]
    unsigned level = SEQ(0).level, embedding = level & 1 ? BC_R : BC_L;
    // W1 to W3
    unsigned previous = sos, strong = sos;
    for (unsigned i = 0; i < count; i++) {
        UnicodeChar *c = &SEQ(i);
        if (c->bidi == BC_NSM) c->bidi = bidi_isolate(previous) || previous == BC_PDI ? BC_ON : previous;
        previous = c->bidi;
        if (c->bidi == BC_L || c->bidi == BC_R || c->bidi == BC_AL) strong = c->bidi;
        else if (c->bidi == BC_EN && strong == BC_AL) c->bidi = BC_AN;
    }
    for (unsigned i = 0; i < count; i++) if (SEQ(i).bidi == BC_AL) SEQ(i).bidi = BC_R;
    // W4 to W6
    for (unsigned i = 1; i + 1 < count; i++) {
        unsigned a = SEQ(i - 1).bidi, b = SEQ(i + 1).bidi, c = SEQ(i).bidi;
        if (a == b && ((a == BC_EN && (c == BC_ES || c == BC_CS)) || (a == BC_AN && c == BC_CS))) SEQ(i).bidi = a;
    }
    for (unsigned i = 0; i < count;) {
        if (SEQ(i).bidi != BC_ET) { i++; continue; }
        unsigned end = i;
        while (end < count && SEQ(end).bidi == BC_ET) end++;
        unsigned to = (i && SEQ(i - 1).bidi == BC_EN) || (end < count && SEQ(end).bidi == BC_EN) ? BC_EN : BC_ON;
        while (i < end) SEQ(i++).bidi = to;
    }
    strong = sos;
    for (unsigned i = 0; i < count; i++) { // W7
        UnicodeChar *c = &SEQ(i);
        if (c->bidi == BC_ES || c->bidi == BC_CS) c->bidi = BC_ON;
        if (c->bidi == BC_L || c->bidi == BC_R) strong = c->bidi;
        else if (c->bidi == BC_EN && strong == BC_L) c->bidi = BC_L;
    }
    // N0: match brackets (BD16), then resolve the pairs in text order.
    struct { uint32_t key; unsigned at; } open[63];
    unsigned depth = 0;
    uint32_t key = 0;
    for (unsigned i = 0; i < count; i++) SEQ(i).link = UINT32_MAX;
    for (unsigned i = 0; i < count; i++) {
        int kind = SEQ(i).bidi == BC_ON ? unicode_bracket(SEQ(i).cp, &key) : 0;
        if (kind == 1) {
            if (depth == 63) break;
            open[depth].key = key;
            open[depth++].at = i;
        } else if (kind == 2) {
            for (unsigned d = depth; d--;) if (open[d].key == key) {
                SEQ(open[d].at).link = i;
                depth = d;
                break;
            }
        }
    }
    strong = sos;
    for (unsigned i = 0; i < count; i++) {
        unsigned close = SEQ(i).link;
        if (close != UINT32_MAX) {
            unsigned to = BC_ON;
            for (unsigned k = i + 1; k < close && to != embedding; k++) {
                unsigned s = bidi_strong(SEQ(k).bidi);
                if (s != BC_ON) to = s;
            }
            // Only the opposite direction inside: take the context before.
            if (to != BC_ON && to != embedding && strong != to) to = embedding;
            if (to != BC_ON) {
                const unsigned both[] = {i, close};
                for (unsigned b = 0; b < 2; b++) {
                    SEQ(both[b]).bidi = to;
                    for (unsigned k = both[b] + 1; k < count && SEQ(k).original == BC_NSM; k++) SEQ(k).bidi = to;
                }
            }
        }
        unsigned s = bidi_strong(SEQ(i).bidi);
        if (s != BC_ON) strong = s;
    }
    // N1 and N2
    for (unsigned i = 0; i < count;) {
        if (!bidi_neutral(SEQ(i).bidi)) { i++; continue; }
        unsigned end = i;
        while (end < count && bidi_neutral(SEQ(end).bidi)) end++;
        unsigned a = i ? bidi_strong(SEQ(i - 1).bidi) : sos, b = end < count ? bidi_strong(SEQ(end).bidi) : eos;
        while (i < end) SEQ(i++).bidi = a == b ? a : embedding;
    }
    for (unsigned i = 0; i < count; i++) { // I1 and I2
        UnicodeChar *c = &SEQ(i);
        if (level & 1) c->level += c->bidi != BC_R;
        else c->level += c->bidi == BC_R ? 1 : c->bidi == BC_L ? 0 : 2;
    }
#undef SEQ
}
// Resolve one paragraph. base is 0, 1 or -1 to detect it. Returns the base
// level and leaves embedding and level in every record.
static unsigned bidi_resolve(UnicodeChar *t, unsigned n, int base) {
    unsigned open = UINT32_MAX;
    for (unsigned i = 0; i < n; i++) { // BD9
        t[i].match = t[i].link = UINT32_MAX;
        t[i].bidi = t[i].original;
        t[i].removed = t[i].visited = 0;
        if (bidi_isolate(t[i].original)) {
            t[i].link = open;
            open = i;
        } else if (t[i].original == BC_PDI && open != UINT32_MAX) {
            t[i].match = open;
            t[open].match = i;
            open = t[open].link;
        } else if (t[i].original == BC_B) open = UINT32_MAX;
    }
    if (base < 0) base = bidi_first_strong(t, 0, n) == 1;
    // X1 to X8
    struct { uint8_t level, override, isolate; } stack[127];
    unsigned top = 0, bad_isolates = 0, bad_embeddings = 0, isolates = 0;
    stack[0].level = base;
    stack[0].override = BC_ON;
    stack[0].isolate = 0;
    for (unsigned i = 0; i < n; i++) {
        unsigned c = t[i].original;
        t[i].level = stack[top].level;
        if (c == BC_BN) { t[i].removed = 1; continue; }
        if (c == BC_B) { t[i].level = base; t[i].embedding = base; continue; }
        if (c == BC_PDF) {
            t[i].removed = 1;
            if (bad_isolates) continue;
            if (bad_embeddings) bad_embeddings--;
            else if (top && !stack[top].isolate) top--;
            continue;
        }
        if (c == BC_PDI) {
            if (bad_isolates) bad_isolates--;
            else if (isolates) {
                bad_embeddings = 0;
                while (!stack[top].isolate) top--;
                top--;
                isolates--;
            }
            t[i].level = stack[top].level;
        }
        int isolate = bidi_isolate(c);
        if (c == BC_LRE || c == BC_RLE || c == BC_LRO || c == BC_RLO || isolate) {
            if (c == BC_FSI)
                c = bidi_first_strong(t, i + 1, t[i].match == UINT32_MAX ? n : t[i].match) == 1 ? BC_RLI : BC_LRI;
            if (!isolate) t[i].removed = 1;
            else if (stack[top].override != BC_ON) t[i].bidi = stack[top].override;
            int right = c == BC_RLE || c == BC_RLO || c == BC_RLI;
            unsigned level = right ? (stack[top].level + 1u) | 1 : (stack[top].level + 2) & ~1u;
            if (level <= 125 && !bad_isolates && !bad_embeddings) {
                isolates += isolate;
                top++;
                stack[top].level = level;
                stack[top].override = c == BC_LRO ? BC_L : c == BC_RLO ? BC_R : BC_ON;
                stack[top].isolate = isolate;
            } else if (isolate) bad_isolates++;
            else if (!bad_isolates) bad_embeddings++;
            continue;
        }
        if (stack[top].override != BC_ON) t[i].bidi = stack[top].override;
    }
    for (unsigned i = 0; i < n; i++) t[i].embedding = t[i].level;
    // X10: collect every isolating run sequence and resolve it. Levels of
    // characters outside the sequence must still be the explicit ones.
    for (unsigned i = 0; i < n; i++) {
        if (t[i].removed || t[i].visited) continue;
        if (t[i].original == BC_PDI && t[i].match != UINT32_MAX && !t[t[i].match].visited) continue;
        unsigned level = t[i].embedding, before = base, after = base, count = 0, last = i;
        for (unsigned k = i; k--;) if (!t[k].removed) { before = t[k].embedding; break; }
        for (unsigned k = i; k < n;) {
            if (t[k].removed) { k++; continue; }
            if (t[k].embedding != level || t[k].visited) break;
            t[k].visited = 1;
            t[count++].order = last = k;
            k = bidi_isolate(t[k].original) && t[k].match != UINT32_MAX ? t[k].match : k + 1;
        }
        if (!(bidi_isolate(t[last].original) && t[last].match == UINT32_MAX))
            for (unsigned k = last + 1; k < n; k++) if (!t[k].removed) { after = t[k].embedding; break; }
        if (before < level) before = level;
        if (after < level) after = level;
        bidi_sequence(t, count, before & 1 ? BC_R : BC_L, after & 1 ? BC_R : BC_L);
    }
    // L1, and removed characters follow their predecessor.
    int trailing = 1;
    for (unsigned i = n; i--;) {
        unsigned c = t[i].original;
        if (c == BC_B || c == BC_S) trailing = 1;
        else if (!(c == BC_WS || c == BC_PDI || bidi_isolate(c) || t[i].removed)) trailing = 0;
        if (trailing) t[i].level = base;
        t[i].visited = trailing;
    }
    for (unsigned i = 0; i < n; i++)
        if (t[i].removed && !t[i].visited) t[i].level = i ? t[i - 1].level : (unsigned)base;
    return base;
}

enum { LINE_NO = 0, LINE_CAN = 1, LINE_MUST = 2 };
#define IS(c, ...) line_is(c, (const uint8_t[]){__VA_ARGS__}, sizeof (uint8_t[]){__VA_ARGS__})
static int line_is(unsigned c, const uint8_t *list, unsigned n) {
    for (unsigned i = 0; i < n; i++) if (list[i] == c) return 1;
    return 0;
}
// out[i] is the opportunity before character i; out[0] is always LINE_NO.
// Numbers follow the regular expression of UAX #14 section 8.2, example 7.
static void line_breaks(const UnicodeChar *t, unsigned n, uint8_t *out) {
    unsigned left = LB_AL;      // class before, combining marks absorbed (LB9)
    unsigned solid = LB_AL;     // last class that is not a space
    unsigned regional = 0, number = 0; // number: 1 digits, 2 closed
    int spaces = 0, start = 1, absorbs = 0;
    for (unsigned i = 0; i < n; i++) {
        unsigned raw = t[i].line, c = raw;
        int mark = raw == LB_CM || raw == LB_ZWJ;
        out[i] = LINE_CAN;
        if (start) out[i] = LINE_NO;
        else {
            unsigned prior = t[i - 1].line;
            if (prior == LB_BK || prior == LB_LF || prior == LB_NL || (prior == LB_CR && raw != LB_LF)) {
                out[i] = LINE_MUST;
                absorbs = 0;
                spaces = 0;
                solid = left = LB_AL;
                number = regional = 0;
                start = 1; // nothing before counts any more
            }
        }
        if (mark && absorbs) { // LB9: the pair is glued, the class stays
            out[i] = LINE_NO;
            continue;
        }
        if (mark) c = LB_AL; // LB10
        if (!start) {
            unsigned next = i + 1;
            while (next < n && (t[next].line == LB_CM || t[next].line == LB_ZWJ)) next++;
            unsigned ahead = next < n ? t[next].line : LB_AL, a = left;
            int no = 0, can = 0;
            if (IS(c, LB_BK, LB_CR, LB_LF, LB_NL, LB_SP, LB_ZW)) no = 1;          // LB6, LB7
            else if (solid == LB_ZW) can = 1;                                     // LB8
            else if (t[i - 1].line == LB_ZWJ) no = 1;                             // LB8a
            else if (c == LB_WJ || (!spaces && (a == LB_WJ || a == LB_GL))) no = 1; // LB11, LB12
            else if (c == LB_GL && !spaces && !IS(a, LB_BA, LB_HY)) no = 1;       // LB12a
            else if (IS(c, LB_CL, LB_CP, LB_CPW, LB_EX, LB_IS, LB_SY)) no = 1;    // LB13
            else if (IS(solid, LB_OP, LB_OPW)) no = 1;                            // LB14
            else if (solid == LB_QU && IS(c, LB_OP, LB_OPW)) no = 1;              // LB15
            else if (IS(solid, LB_CL, LB_CP, LB_CPW) && c == LB_NS) no = 1;       // LB16
            else if (solid == LB_B2 && c == LB_B2) no = 1;                        // LB17
            else if (spaces) can = 1;                                             // LB18
            else if (c == LB_QU || a == LB_QU) no = 1;                            // LB19
            else if (c == LB_CB || a == LB_CB) can = 1;                           // LB20
            else if (IS(c, LB_BA, LB_HY, LB_NS) || a == LB_BB) no = 1;            // LB21
            else if (regional & 0x100 && IS(a, LB_HY, LB_BA)) no = 1;             // LB21a
            else if (a == LB_SY && c == LB_HL) no = 1;                            // LB21b
            else if (c == LB_IN) no = 1;                                          // LB22
            else if (IS(a, LB_AL, LB_HL) && c == LB_NU) no = 1;                   // LB23
            else if (a == LB_NU && IS(c, LB_AL, LB_HL)) no = 1;
            else if (a == LB_PR && IS(c, LB_ID, LB_IDX, LB_EB, LB_EM)) no = 1;    // LB23a
            else if (IS(a, LB_ID, LB_IDX, LB_EB, LB_EM) && c == LB_PO) no = 1;
            else if (IS(a, LB_PR, LB_PO) && IS(c, LB_AL, LB_HL)) no = 1;          // LB24
            else if (IS(a, LB_AL, LB_HL) && IS(c, LB_PR, LB_PO)) no = 1;
            else if (number && IS(c, LB_PO, LB_PR)) no = 1;                       // LB25
            else if (number == 1 && c == LB_NU) no = 1;
            else if (IS(a, LB_PR, LB_PO, LB_OP, LB_OPW, LB_HY) && c == LB_NU) no = 1;
            else if (IS(a, LB_PR, LB_PO) && IS(c, LB_OP, LB_OPW, LB_HY) && ahead == LB_NU) no = 1;
            else if (a == LB_JL && IS(c, LB_JL, LB_JV, LB_H2, LB_H3)) no = 1;     // LB26
            else if (IS(a, LB_JV, LB_H2) && IS(c, LB_JV, LB_JT)) no = 1;
            else if (IS(a, LB_JT, LB_H3) && c == LB_JT) no = 1;
            else if (IS(a, LB_JL, LB_JV, LB_JT, LB_H2, LB_H3) && c == LB_PO) no = 1; // LB27
            else if (a == LB_PR && IS(c, LB_JL, LB_JV, LB_JT, LB_H2, LB_H3)) no = 1;
            else if (IS(a, LB_AL, LB_HL, LB_IS) && IS(c, LB_AL, LB_HL)) no = 1;   // LB28, LB29
            else if (IS(a, LB_AL, LB_HL, LB_NU) && c == LB_OP) no = 1;            // LB30
            else if (a == LB_CP && IS(c, LB_AL, LB_HL, LB_NU)) no = 1;
            else if (a == LB_RI && c == LB_RI && (regional & 1)) no = 1;          // LB30a
            else if (IS(a, LB_EB, LB_IDX) && c == LB_EM) no = 1;                  // LB30b
            if (no && !can) out[i] = LINE_NO;
        }
        // State for the next position. Bit 8 remembers a Hebrew letter that
        // was followed directly by a hyphen.
        unsigned hebrew = !start && !spaces && left == LB_HL && IS(c, LB_HY, LB_BA) ? 0x100 : 0;
        regional = (c == LB_RI ? ((regional & 1) ^ 1) : 0) | hebrew;
        if (c == LB_NU) number = 1;
        else if (number == 1 && IS(c, LB_SY, LB_IS)) number = 1;
        else if (number == 1 && IS(c, LB_CL, LB_CP, LB_CPW)) number = 2;
        else number = 0;
        spaces = c == LB_SP;
        if (!spaces) solid = c;
        else if (start) solid = LB_AL;
        left = c;
        absorbs = !IS(c, LB_BK, LB_CR, LB_LF, LB_NL, LB_SP, LB_ZW);
        start = 0;
    }
}
#undef IS
